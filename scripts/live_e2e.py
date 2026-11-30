"""End-to-end checks of live tracking and delays against a running Compose stack (feature 004).

Uses only the published contracts (specs/004-live-tracking-delays/contracts/) and the Python
standard library. Run after `docker compose up -d --wait`:
    python3 scripts/live_e2e.py

It posts telemetry through the gateway as LIVE_E2E_VEHICLE (default bus-03) with the key in
LIVE_E2E_BUS_KEY (default: the development key Compose gives that bus); the key is never
printed. It stops and restarts components with `docker compose` and counts rows with psql in
the postgres container. A check it cannot make is printed as "not verified" with the reason.

Exit status: 0 only when every check ran and passed; 1 when any check failed; 2 when none
failed but some were not verified, so a run that skipped checks never looks like a pass.

Quickstart scenarios 9 to 11: delay through the pipeline, the live stream, position freshness
(evidence only, not the NFR-12 claim, which feature 015 measures), an outage of telemetry and
NATS, and a core kill and restart while stop events are sent.
"""
import datetime as dt
import json
import os
import statistics
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request

CORE = f"http://127.0.0.1:{os.environ.get('CORE_PORT', '8080')}"
WEB = f"http://127.0.0.1:{os.environ.get('WEB_PORT', '8082')}"
GATEWAY = f"http://127.0.0.1:{os.environ.get('GATEWAY_PORT', '8083')}"
VEHICLE = os.environ.get("LIVE_E2E_VEHICLE", "bus-03")
# DEV-ONLY default: the key Compose's DEVICE_KEYS gives bus-03.
BUS_KEY = os.environ.get("LIVE_E2E_BUS_KEY", "dev-key-03")
LINES = ("S1", "S2", "U1", "U2", "U3")

failures = []
unverified = []


def now():
    return dt.datetime.now(dt.timezone.utc)


def stamp(moment):
    return moment.isoformat().replace("+00:00", "Z")


def instant(text):
    return dt.datetime.fromisoformat(text.replace("Z", "+00:00"))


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


def eventually(label, condition, seconds=60):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            if condition():
                print(f"ok    {label}")
                return True
        except (OSError, urllib.error.URLError, KeyError, ValueError, IndexError, StopIteration):
            pass
        time.sleep(1)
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


def send(message):
    """Posts one telemetry message as VEHICLE; returns the HTTP status."""
    status, _, _ = request("POST", f"{GATEWAY}/api/v1/telemetry", message, {"x-device-key": BUS_KEY})
    return status


def vehicle():
    status, _, body = request("GET", f"{CORE}/api/v1/vehicles")
    assert status == 200, status
    return next(v for v in body if v["vehicle_id"] == VEHICLE)


def finished_trips(count):
    """Trips of the active timetable whose last stop was at least two minutes ago, latest first,
    skipping trips that already have live state, so the script can run again on the same stack."""
    used = set(psql("SELECT dated_trip_id FROM live_trips").splitlines())
    found = []
    for date in (now().date(), now().date() - dt.timedelta(days=1)):
        for line in LINES:
            status, _, body = request("GET", f"{CORE}/api/v1/trips?line={line}&date={date.isoformat()}")
            if status != 200:
                continue
            for trip in body["trips"]:
                last = instant(trip["stop_times"][-1]["expected_at"])
                if last <= now() - dt.timedelta(minutes=2) and trip["dated_trip_id"] not in used:
                    found.append((last, trip))
    found.sort(key=lambda item: item[0], reverse=True)
    trips = []
    for _, trip in found:
        if trip["dated_trip_id"] not in {t["dated_trip_id"] for t in trips}:
            trips.append(trip)
        if len(trips) == count:
            return trips
    raise SystemExit("no finished trips of the active timetable today or yesterday")


class Sequence:
    """Sequences above anything the simulator sends, increasing across runs."""

    def __init__(self):
        self.value = int(time.time() * 1000)
        self.first = self.value + 1

    def next(self):
        self.value += 1
        return self.value


def stop_event(trip, stop_time, kind, recorded, sequence):
    """A stop event recorded now: an old `recorded_at` would be backlog that the silence sweep
    may already have ended (LIV-019 c), which is not what these checks are about."""
    return {
        "kind": "stop", "vehicle_id": VEHICLE, "trip_id": trip["dated_trip_id"],
        "stop_id": stop_time["stop_id"], "event": kind, "recorded_at": stamp(recorded),
        "sequence": sequence,
    }


def whole_seconds_now():
    return now().replace(microsecond=0)


def stop_rows(dated_trip_id, sequence):
    """Stop events of this run for the trip."""
    return int(psql(f"SELECT count(*) FROM stop_events WHERE dated_trip_id = '{dated_trip_id}' "
                    f"AND vehicle_id = '{VEHICLE}' AND sequence >= {sequence.first}"))


def delay_through_the_pipeline(trip, sequence):
    print(f"-- delay: {trip['dated_trip_id']}")
    first_stop = trip["stop_times"][0]
    recorded = whole_seconds_now()
    expected_delay = int((recorded - instant(first_stop["expected_at"])).total_seconds())
    message = stop_event(trip, first_stop, "departure", recorded, sequence.next())
    check("gateway accepts a stop event", send(message) == 202)
    eventually(
        f"/vehicles shows the trip and its delay ({expected_delay} s)",
        lambda: (vehicle()["trip_id"], vehicle()["delay_seconds"]) == (trip["dated_trip_id"], expected_delay),
        30,
    )
    check("gateway accepts the same message again", send(message) == 202)
    time.sleep(3)
    check("the copy adds no stop event", stop_rows(trip["dated_trip_id"], sequence) == 1)


def live_stream():
    print("-- live stream through passenger-web")
    response = open_stream()
    if response is None:
        return
    with response:
        check("text/event-stream", response.headers["content-type"].startswith("text/event-stream"))
        events = read_events(response, seconds=30)
    check("stream starts with a snapshot", bool(events) and events[0][0] == "snapshot")
    ages = [(received - instant(data["recorded_at"])).total_seconds()
            for name, data, received in events[1:] if name == "vehicle" and not data["stale"]]
    check("position pushed without polling", bool(ages))
    if ages:
        print(f"evidence  freshness at the subscriber over 30 s: {len(ages)} positions, "
              f"median {statistics.median(ages):.1f} s, max {max(ages):.1f} s (not the NFR-12 claim)")


def open_stream():
    """/api/v1/live through passenger-web, or None after recording a failure. A 501 is a failure:
    the route is served since its access-matrix row was approved."""
    try:
        return urllib.request.urlopen(f"{WEB}/api/v1/live", timeout=20)
    except urllib.error.HTTPError as error:
        check("/api/v1/live answers through passenger-web", False, f"status {error.code}")
    except OSError as error:
        check("/api/v1/live answers through passenger-web", False, str(error))
    return None


def read_events(response, seconds, events=None):
    """(event, data, received_at) for each SSE event received within `seconds`, appended to
    `events` as they arrive when a list is given."""
    events, name, deadline = [] if events is None else events, None, time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            line = response.readline().decode().rstrip("\n")
        except OSError:
            break
        if line.startswith("event: "):
            name = line[len("event: "):]
        elif line.startswith("data: ") and name:
            events.append((name, json.loads(line[len("data: "):]), now()))
            name = None
    return events


def api_freshness():
    print("-- position freshness through /vehicles (evidence only)")
    ages, buses = [], set()
    for _ in range(30):
        status, _, body = request("GET", f"{CORE}/api/v1/vehicles")
        if status == 200:
            for v in body:
                if not v["stale"]:
                    ages.append((now() - instant(v["recorded_at"])).total_seconds())
                    buses.add(v["vehicle_id"])
        time.sleep(1)
    if ages:
        print(f"evidence  {len(buses)} buses reporting, {len(ages)} samples over 30 s: position age "
              f"median {statistics.median(ages):.1f} s, max {max(ages):.1f} s (not the NFR-12 claim)")
    else:
        not_verified("position freshness through /vehicles", "no bus was reporting")


def outage(sequence):
    print("-- telemetry, simulator and NATS stopped")
    stream, events, reader = open_stream(), [], None
    if stream is not None:
        reader = threading.Thread(target=read_events, args=(stream, 70, events), daemon=True)
        reader.start()
        time.sleep(2)  # the snapshot arrives before the simulator stops
    compose("stop", "telemetry-gateway", "bus-simulator", "nats")
    try:
        status, _, _ = request("GET", f"{CORE}/api/v1/lines")
        check("browsing answers without telemetry", status == 200)
        status, _, _ = request("GET", f"{WEB}/api/v1/lines")
        check("browsing answers through passenger-web", status == 200)
        eventually(
            "every bus is position unknown within 40 s",
            lambda: all(v["stale"] for v in request("GET", f"{CORE}/api/v1/vehicles")[2]),
            45,
        )
        if reader is not None:
            reader.join()
            stream.close()
            unknown_on_the_stream(events)
    finally:
        compose("up", "-d", "--no-build", "--wait", "nats", "telemetry-gateway", "bus-simulator")
    status_message = {"kind": "status", "vehicle_id": VEHICLE, "status": "breakdown",
                      "recorded_at": stamp(now()), "sequence": sequence.next()}
    eventually("gateway accepts telemetry again", lambda: send(status_message) == 202, 60)
    eventually("a status sent after the restart reaches /vehicles",
               lambda: vehicle()["status"] == "breakdown", 30)
    send({**status_message, "status": "in_service", "recorded_at": stamp(now()), "sequence": sequence.next()})
    resumed = False
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline and not resumed:
        resumed = any(not v["stale"] for v in request("GET", f"{CORE}/api/v1/vehicles")[2])
        time.sleep(2)
    if resumed:
        print("ok    simulator positions are live again")
    else:
        not_verified("simulator positions live again within 60 s",
                     "main's simulator restarts its sequence at 1, below the persisted watermark (PR #55)")


def unknown_on_the_stream(events):
    """Each bus live in the snapshot is sent as position unknown within 40 s of its last
    position (SC-002, quickstart 9), through passenger-web."""
    label = "position unknown within 40 s on the stream"
    if not events or events[0][0] != "snapshot":
        check(label, False, "the stream did not start with a snapshot")
        return
    live = {v["vehicle_id"] for v in events[0][1]["vehicles"] if not v["stale"]}
    if not live:
        not_verified(label, "no bus was live when the stream opened")
        return
    ages = {}
    for name, data, received in events[1:]:
        if name == "vehicle" and data["stale"] and data["vehicle_id"] in live:
            ages.setdefault(data["vehicle_id"], (received - instant(data["recorded_at"])).total_seconds())
    missing = sorted(live - ages.keys())
    late = {vehicle: age for vehicle, age in ages.items() if age > 40}
    check(label, not missing and not late, f"missing {missing}, late {late}")
    if ages:
        print(f"evidence  {len(ages)} buses sent as unknown {min(ages.values()):.1f} to "
              f"{max(ages.values()):.1f} s after their last position")


def core_restart(trip, sequence):
    print(f"-- core killed and restarted while stop events are sent: {trip['dated_trip_id']}")
    messages = []
    recorded = whole_seconds_now()
    for stop_time in trip["stop_times"]:
        for kind in ("arrival", "departure"):
            messages.append(stop_event(trip, stop_time, kind, recorded, sequence.next()))
    accepted = []

    def sender():
        for message in messages:
            accepted.append(send(message))
            time.sleep(0.3)

    thread = threading.Thread(target=sender)
    thread.start()
    time.sleep(0.3 * len(messages) / 2)
    compose("kill", "core-api")
    time.sleep(2)
    compose("up", "-d", "--no-build", "--wait", "core-api")
    thread.join()
    check(f"gateway accepted all {len(messages)} stop events", accepted == [202] * len(messages), str(accepted))
    eventually(
        f"after the restart all {len(messages)} stop events are stored",
        lambda: stop_rows(trip["dated_trip_id"], sequence) == len(messages),
        90,
    )
    send(messages[0])
    time.sleep(3)
    check("a resent event adds nothing", stop_rows(trip["dated_trip_id"], sequence) == len(messages))
    duplicates = psql(
        f"SELECT count(*) - count(DISTINCT (vehicle_id, sequence)) FROM stop_events "
        f"WHERE dated_trip_id = '{trip['dated_trip_id']}'"
    )
    check("no duplicate stop events", duplicates == "0", duplicates)
    ended = psql(f"SELECT state || ':' || coalesce(ended_reason, '') FROM live_trips "
                 f"WHERE dated_trip_id = '{trip['dated_trip_id']}'")
    check("the trip ended at its last stop", ended == "ended:last_stop", ended)
    status, _, detail = request("GET", f"{WEB}/api/v1/live/trips/{trip['dated_trip_id']}")
    check(
        "/api/v1/live/trips/{id} through passenger-web shows the ended trip and every stop event",
        status == 200 and detail["state"] == "ended" and detail["ended_reason"] == "last_stop"
        and len(detail["stop_events"]) == len(messages),
        f"status {status}",
    )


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
    sequence = Sequence()
    first, second = finished_trips(2)
    delay_through_the_pipeline(first, sequence)
    live_stream()
    api_freshness()
    outage(sequence)
    core_restart(second, sequence)
    print(f"\n{len(failures)} failed, {len(unverified)} not verified")
    for label in unverified:
        print(f"  not verified: {label}")
    sys.exit(exit_status(failures, unverified))


if __name__ == "__main__":
    main()
