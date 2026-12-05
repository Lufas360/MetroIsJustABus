"""End-to-end checks of occupancy against a running Compose stack (feature 012).

Uses only the published contracts (specs/012-occupancy/contracts/, 004's live contract and the
README's development credentials) and the Python standard library. Run after
`docker compose up -d --wait`:
    python3 scripts/occupancy_e2e.py

It posts stop events and door counts through the gateway as OCC_E2E_VEHICLE (default bus-03)
with the key in OCC_E2E_BUS_KEY (default: the development key Compose gives that bus); the key is
never printed. Counts are posted by the script: the simulator's door counts come with 003, and
the simulator is stopped while the script runs, because its trip-less positions would end the
test trip (004 LIV-019), then started again. It stops and starts core-api with `docker compose`
(which honours COMPOSE_PROJECT_NAME) and reads rows with psql in the postgres container. A check
it cannot make is printed as "not verified" with the reason.

Exit status: 0 only when every check ran and passed; 1 when any check failed; 2 when none
failed but some were not verified, so a run that skipped checks never looks like a pass.

Quickstart scenarios 11, 12 and 16: the level through the gateway, the live stream and the
passenger route, with the time from a count to its `trip` event recorded as evidence (SC-007,
not an NFR-12 claim); a core stop while counts are posted, then each count stored once; and a
valid ticket accepted on a full bus without any change to occupancy (FR-30).

Do not demonstrate occupancy on a stack without 003's #55 (persisted simulator sequence): a bus
that reuses a sequence has its counts taken as duplicates (plan.md "Dependencies on other work").
Counts posted while core is stopped are kept by the stream for its retention (24 h on this
stack until #57), so the restart check runs well inside that window.
"""
import datetime as dt
import json
import os
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request
import uuid

CORE = f"http://127.0.0.1:{os.environ.get('CORE_PORT', '8080')}"
WEB = f"http://127.0.0.1:{os.environ.get('WEB_PORT', '8082')}"
GATEWAY = f"http://127.0.0.1:{os.environ.get('GATEWAY_PORT', '8083')}"
VEHICLE = os.environ.get("OCC_E2E_VEHICLE", "bus-03")
# DEV-ONLY default: the key Compose's DEVICE_KEYS gives bus-03.
BUS_KEY = os.environ.get("OCC_E2E_BUS_KEY", "dev-key-03")
LINES = ("S1", "S2", "U1", "U2", "U3")
# DEV-ONLY: the development identities the README lists.
ADMIN = ("admin@metro.test", "dev-admin-pass")
PASSENGER = ("passenger@metro.test", "dev-passenger-pass")
APPROVED_CARD = "4242424242424242"
# No passenger-facing body or live event may contain these (OCC-009).
FORBIDDEN = ("raw_count", "capacity", "seated", "out_of_range", "flagged", "flagged_counts")

failures = []
unverified = []
# The identities of the counts this run sent, copies included once.
sent_counts = set()


def now():
    return dt.datetime.now(dt.timezone.utc)


def stamp(moment):
    return moment.isoformat().replace("+00:00", "Z")


def request(method, url, body=None, headers=None, timeout=10):
    """Returns (status, headers, parsed JSON body or None)."""
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(url, data=data, method=method, headers=headers or {})
    if data is not None:
        req.add_header("content-type", "application/json")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as response:
            status, response_headers, raw = response.status, response.headers, response.read()
    except urllib.error.HTTPError as error:
        status, response_headers, raw = error.code, error.headers, error.read()
    try:
        return status, response_headers, json.loads(raw)
    except ValueError:
        return status, response_headers, None


def check(label, condition, detail=""):
    if condition:
        print(f"ok    {label}")
    else:
        print(f"FAIL  {label} {detail}")
        failures.append(label)


def not_verified(label, reason):
    print(f"--    not verified: {label} ({reason})")
    unverified.append(label)


def eventually(label, condition, seconds=30):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            if condition():
                print(f"ok    {label}")
                return True
        except (OSError, urllib.error.URLError, KeyError, ValueError, IndexError, TypeError, StopIteration):
            pass
        time.sleep(0.5)
    print(f"FAIL  {label} (timed out after {seconds} s)")
    failures.append(label)
    return False


def compose(*arguments):
    subprocess.run(["docker", "compose", *arguments], check=True, capture_output=True, timeout=180)


def psql(sql):
    result = subprocess.run(
        ["docker", "compose", "exec", "-T", "postgres", "psql", "-U", "metro", "-d", "core", "-At", "-c", sql],
        check=True, capture_output=True, text=True, timeout=60,
    )
    return result.stdout.strip()


def keys_of(value):
    if isinstance(value, dict):
        return set(value) | set().union(*(keys_of(v) for v in value.values()))
    if isinstance(value, list):
        return set().union(*(keys_of(v) for v in value)) if value else set()
    return set()


def no_forbidden_key(value):
    return not keys_of(value) & set(FORBIDDEN)


def send(message):
    """Posts one telemetry message as VEHICLE; returns the HTTP status."""
    status, _, _ = request("POST", f"{GATEWAY}/api/v1/telemetry", message, {"x-device-key": BUS_KEY})
    return status


class Sequence:
    """Sequences above anything the simulator sends, increasing across runs."""

    def __init__(self):
        self.value = int(time.time() * 1000)
        self.first = self.value + 1

    def next(self):
        self.value += 1
        return self.value


def sign_in(email, password):
    status, _, body = request("POST", f"{CORE}/api/v1/auth/login", {"email": email, "password": password})
    if status != 200 or not body or "access_token" not in body:
        raise SystemExit(f"cannot sign in as {email}: {status}")
    return {"Authorization": "Bearer " + body["access_token"]}


def level_for(raw, capacity):
    """The contract's rule (http-api.md, "Level"), written independently of the service."""
    c = min(max(raw, 0), capacity)
    if 5 * c < 2 * capacity:
        return "low"
    if 5 * c > 4 * capacity:
        return "full"
    return "medium"


def pick_trip():
    """A trip of today's active timetable with at least three stops that has no live state and no
    occupancy of VEHICLE yet, so the script can run again on the same stack."""
    used = set(psql("SELECT dated_trip_id FROM live_trips").splitlines())
    used |= set(psql(f"SELECT dated_trip_id FROM trip_occupancy WHERE vehicle_id = '{VEHICLE}'").splitlines())
    for line in LINES:
        status, _, body = request("GET", f"{CORE}/api/v1/trips?line={line}&date={now().date().isoformat()}")
        if status != 200:
            continue
        for trip in body["trips"]:
            if trip["dated_trip_id"] not in used and len(trip["stop_times"]) >= 3:
                return trip
    raise SystemExit("no unused trip of the active timetable today")


def live_trip(dated_trip_id, base=CORE):
    status, _, body = request("GET", f"{base}/api/v1/live/trips")
    assert status == 200, status
    return next(t for t in body if t["dated_trip_id"] == dated_trip_id)


def passenger_view(dated_trip_id):
    status, _, body = request("GET", f"{WEB}/api/v1/trips/{dated_trip_id}/occupancy")
    assert status == 200, status
    return body


def count_message(trip, stop_time, boarded, alighted, sequence):
    sent_counts.add(sequence)
    return {
        "kind": "passenger_count", "vehicle_id": VEHICLE, "trip_id": trip["dated_trip_id"],
        "stop_id": stop_time["stop_id"], "boarded": boarded, "alighted": alighted,
        "recorded_at": stamp(now()), "sequence": sequence,
    }


def stop_message(trip, stop_time, kind, sequence):
    return {
        "kind": "stop", "vehicle_id": VEHICLE, "trip_id": trip["dated_trip_id"],
        "stop_id": stop_time["stop_id"], "event": kind, "recorded_at": stamp(now()),
        "sequence": sequence,
    }


def run_counts(sequence):
    """`(stored, distinct identities)` of this run's counts."""
    stored, distinct = psql(
        f"SELECT count(*), count(DISTINCT sequence) FROM passenger_counts "
        f"WHERE vehicle_id = '{VEHICLE}' AND sequence >= {sequence.first}"
    ).split("|")
    return int(stored), int(distinct)


def raw_count(trip):
    text = psql(f"SELECT raw_count FROM trip_occupancy WHERE dated_trip_id = '{trip['dated_trip_id']}' "
                f"AND vehicle_id = '{VEHICLE}'")
    return int(text) if text else None


def read_events(response, events, stop):
    """Appends (event, data, received_at) for each SSE event until `stop` is set."""
    name = None
    while not stop.is_set():
        try:
            line = response.readline().decode().rstrip("\n")
        except (OSError, AttributeError, ValueError):
            # Closing the stream from the main thread interrupts this read.
            break
        if not line and response.closed:
            break
        if line.startswith("event: "):
            name = line[len("event: "):]
        elif line.startswith("data: ") and name:
            events.append((name, json.loads(line[len("data: "):]), now()))
            name = None


def activate(trip, sequence):
    print(f"-- trip {trip['dated_trip_id']} activated by {VEHICLE}")
    check("gateway accepts the departure", send(stop_message(trip, trip["stop_times"][0], "departure", sequence.next())) == 202)
    eventually("the trip is active with the vehicle and no level yet",
               lambda: (live_trip(trip["dated_trip_id"])["vehicle_id"], live_trip(trip["dated_trip_id"])["occupancy_level"])
               == (VEHICLE, None))
    view = passenger_view(trip["dated_trip_id"])
    check("passenger route: active, level unknown",
          (view["active"], view["level"], view["as_of"]) == (True, None, None), str(view))


def level_live(trip, sequence, capacity):
    print("-- level through the gateway, the live stream and the passenger route")
    stop_time = trip["stop_times"][1]
    try:
        stream = urllib.request.urlopen(f"{WEB}/api/v1/live", timeout=30)
    except (urllib.error.URLError, OSError) as error:
        check("/api/v1/live answers through passenger-web", False, str(error))
        return []
    events, stop = [], threading.Event()
    reader = threading.Thread(target=read_events, args=(stream, events, stop), daemon=True)
    reader.start()
    time.sleep(2)  # the snapshot arrives first
    check("gateway accepts a count", send(count_message(trip, stop_time, 1, 0, sequence.next())) == 202)
    eventually("the level becomes known (low)", lambda: live_trip(trip["dated_trip_id"])["occupancy_level"] == "low")
    medium = -(-2 * capacity // 5)  # the smallest count that is medium
    message = count_message(trip, stop_time, medium - 1, 0, sequence.next())
    posted = now()
    check("gateway accepts a count that makes it medium", send(message) == 202)
    received = None
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline and received is None:
        received = next((at for name, data, at in events
                         if name == "trip" and data.get("dated_trip_id") == trip["dated_trip_id"]
                         and data.get("occupancy_level") == "medium"), None)
        time.sleep(0.1)
    check("a trip event with level medium arrives on the stream", received is not None)
    if received is not None:
        print(f"evidence  count posted to trip event: {(received - posted).total_seconds():.2f} s "
              f"(SC-007, one sample, not the NFR-12 claim)")
    check("/api/v1/live/trips through passenger-web shows medium",
          live_trip(trip["dated_trip_id"], WEB)["occupancy_level"] == "medium")
    view = passenger_view(trip["dated_trip_id"])
    check("passenger route shows medium with as_of", view["level"] == "medium" and view["as_of"] is not None, str(view))
    check("no count, capacity or flag in the passenger answer", no_forbidden_key(view), str(view))
    stop.set()
    stream.close()
    check("no count, capacity or flag in any live event",
          all(no_forbidden_key(data) for _, data, _ in events), "")
    # A copy of the last count changes nothing.
    stored = run_counts(sequence)[0]
    check("gateway accepts the same count again", send(message) == 202)
    time.sleep(3)
    check("the copy adds no count", run_counts(sequence)[0] == stored)
    return medium


def core_restart(trip, sequence, expected):
    print("-- core stopped while counts are posted")
    compose("stop", "core-api")
    posted = []
    try:
        for stop_time in trip["stop_times"][:3]:
            message = count_message(trip, stop_time, 1, 0, sequence.next())
            posted.append(send(message))
    finally:
        compose("up", "-d", "--no-build", "--wait", "core-api")
    check(f"gateway accepted {len(posted)} counts while core was down", posted == [202] * len(posted), str(posted))
    expected += len(posted)
    eventually("after the restart every count of this run is stored",
               lambda: run_counts(sequence)[0] == len(sent_counts), 90)
    stored, distinct = run_counts(sequence)
    check("no count is stored twice", stored == distinct, f"{stored} rows, {distinct} identities")
    check(f"the occupancy is the sum of the posted counts ({expected})", raw_count(trip) == expected, str(raw_count(trip)))
    return expected


def full_bus_validation(trip, sequence, capacity, raw):
    print("-- FR-30: a valid ticket on a full bus")
    status, _, _ = request("POST", f"{CORE}/api/v1/validations", {"token": "x"})
    if status == 501:
        not_verified("validation on a full bus", "POST /api/v1/validations answers 501 (007 absent)")
        return
    over = capacity + 5 - raw
    check("gateway accepts a count above capacity",
          send(count_message(trip, trip["stop_times"][2], over, 0, sequence.next())) == 202)
    eventually("the trip is full", lambda: passenger_view(trip["dated_trip_id"])["level"] == "full")
    admin = sign_in(*ADMIN)
    device = "e2e-occ-validator-" + uuid.uuid4().hex[:8]
    status, _, _ = request("POST", f"{CORE}/api/v1/admin/devices", {
        "id": device, "name": "Occupancy e2e validator", "device_type": "validator", "bus_id": VEHICLE,
    }, admin)
    check("a validator linked to the bus is registered", status == 201, status)
    status, _, issued = request("POST", f"{CORE}/api/v1/admin/devices/{device}/keys", {}, admin)
    if status != 201:
        check("a key is issued to the validator", False, status)
        return
    passenger = sign_in(*PASSENGER)
    status, _, order = request("POST", f"{CORE}/api/v1/orders",
                               {"ticket_type_id": "single-ride", "card_number": APPROVED_CARD},
                               dict(passenger, **{"Idempotency-Key": str(uuid.uuid4())}))
    if status not in (200, 201) or not order or order.get("state") != "issued":
        check("a ticket is bought", False, status)
        return
    status, _, qr = request("GET", f"{CORE}/api/v1/tickets/{order['ticket_id']}/qr", headers=passenger)
    before = psql(f"SELECT to_jsonb(o) - 'updated_at' FROM trip_occupancy o WHERE dated_trip_id = '{trip['dated_trip_id']}'")
    counts_before = psql("SELECT count(*) FROM passenger_counts")
    status, _, result = request("POST", f"{CORE}/api/v1/validations", {"token": qr["token"]},
                                {"X-Device-Key": issued["key"], "Idempotency-Key": str(uuid.uuid4())})
    check("the valid ticket is accepted on the full bus",
          status == 200 and result and result.get("result") == "accepted", f"{status} {result}")
    after = psql(f"SELECT to_jsonb(o) - 'updated_at' FROM trip_occupancy o WHERE dated_trip_id = '{trip['dated_trip_id']}'")
    check("the validation changed no occupancy value", before == after)
    check("the validation stored no count", counts_before == psql("SELECT count(*) FROM passenger_counts"))


def end_trip(trip, sequence):
    print("-- trip ended at its last stop")
    send(stop_message(trip, trip["stop_times"][-1], "arrival", sequence.next()))
    eventually("the passenger route shows no level once the trip ended",
               lambda: (passenger_view(trip["dated_trip_id"])["active"], passenger_view(trip["dated_trip_id"])["level"])
               == (False, None))


def exit_status(failed, skipped):
    """1 for any failure, else 2 for any check not verified, else 0."""
    if failed:
        return 1
    return 2 if skipped else 0


def main():
    try:
        status, _, _ = request("GET", f"{CORE}/readyz")
    except OSError as error:
        raise SystemExit(f"core-api is not reachable at {CORE} ({error}); start the stack first")
    if status != 200:
        raise SystemExit(f"core-api is not ready ({status}); start the stack first")
    admin = sign_in(*ADMIN)
    status, _, capacity = request("GET", f"{CORE}/api/v1/admin/devices/{VEHICLE}/capacity", headers=admin)
    if status != 200:
        raise SystemExit(f"cannot read {VEHICLE}'s capacity: {status}")
    capacity = capacity["capacity"]
    print(f"{VEHICLE} capacity {capacity}; the levels are {level_for(0, capacity)}, "
          f"{level_for(-(-2 * capacity // 5), capacity)}, {level_for(capacity, capacity)} at 0, 40%, 100%")
    compose("stop", "bus-simulator")
    try:
        sequence = Sequence()
        trip = pick_trip()
        activate(trip, sequence)
        raw = level_live(trip, sequence, capacity)
        if raw:
            raw = core_restart(trip, sequence, raw)
            full_bus_validation(trip, sequence, capacity, raw)
        end_trip(trip, sequence)
    finally:
        compose("up", "-d", "--no-build", "--wait", "bus-simulator")
    print(f"\n{len(failures)} failed, {len(unverified)} not verified")
    for label in unverified:
        print(f"  not verified: {label}")
    sys.exit(exit_status(failures, unverified))


if __name__ == "__main__":
    main()
