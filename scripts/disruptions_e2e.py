"""End-to-end checks of disruptions against a running Compose stack (feature 005, task T040).

Uses only the published contracts (specs/005-disruptions/contracts/) and the Python standard
library. Run after `docker compose up -d --wait`; for a separate stack, export
COMPOSE_PROJECT_NAME (and IMAGE_TAG) so the `docker compose` commands below reach it:
    COMPOSE_PROJECT_NAME=metro-005 IMAGE_TAG=005 python3 scripts/disruptions_e2e.py

The simulator's fault route still answers 501 on main (its control API is in #56), so the bus is
delayed by posting a stop event through the gateway as DISRUPTIONS_E2E_VEHICLE (default bus-03),
as scripts/live_e2e.py does, with the key in DISRUPTIONS_E2E_BUS_KEY (default: the development
key Compose gives that bus). Staff calls sign in as DISRUPTIONS_E2E_OPERATOR with the password in
DISRUPTIONS_E2E_OPERATOR_PASSWORD (defaults: the seeded development operator). Keys and
passwords are never printed. A check it cannot make is printed as "not verified" with the reason.

Exit status: 0 only when every check ran and passed; 1 when any check failed; 2 when none failed
but some were not verified, so a run that skipped checks never looks like a pass.

Quickstart section 7: a delay of more than 5 minutes becomes an automatic disruption listed to
passengers and staff, with the time from the stop event to the list entry recorded for SC-002;
with NATS and notifications stopped, disruptions are still created and listed, and every event
is published once NATS returns (SC-009, NFR-10, NFR-13; the NATS half of T015).
"""
import datetime as dt
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid

CORE = f"http://127.0.0.1:{os.environ.get('CORE_PORT', '8080')}"
WEB = f"http://127.0.0.1:{os.environ.get('WEB_PORT', '8082')}"
GATEWAY = f"http://127.0.0.1:{os.environ.get('GATEWAY_PORT', '8083')}"
VEHICLE = os.environ.get("DISRUPTIONS_E2E_VEHICLE", "bus-03")
# DEV-ONLY defaults: the key Compose's DEVICE_KEYS gives bus-03 and the seeded operator.
BUS_KEY = os.environ.get("DISRUPTIONS_E2E_BUS_KEY", "dev-key-03")
OPERATOR = os.environ.get("DISRUPTIONS_E2E_OPERATOR", "operator@metro.test")
OPERATOR_PASSWORD = os.environ.get("DISRUPTIONS_E2E_OPERATOR_PASSWORD", "dev-operator-pass")
PASSENGER = os.environ.get("DISRUPTIONS_E2E_PASSENGER", "passenger@metro.test")
PASSENGER_PASSWORD = os.environ.get("DISRUPTIONS_E2E_PASSENGER_PASSWORD", "dev-passenger-pass")
LINES = ("S1", "S2", "U1", "U2", "U3")
SUBJECT = "core.v1.disruption.changed"
AUTOMATIC_DESCRIPTION = "Trip delayed by more than 5 minutes."

failures = []
unverified = []


def now():
    return dt.datetime.now(dt.timezone.utc)


def stamp(moment):
    return moment.isoformat().replace("+00:00", "Z")


def instant(text):
    return dt.datetime.fromisoformat(text.replace("Z", "+00:00"))


def request(method, url, body=None, headers=None, timeout=10):
    """Returns (status, parsed JSON body or None)."""
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(url, data=data, method=method, headers=headers or {})
    if data is not None:
        req.add_header("content-type", "application/json")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as response:
            status, raw = response.status, response.read()
    except urllib.error.HTTPError as error:
        status, raw = error.code, error.read()
    try:
        return status, json.loads(raw)
    except ValueError:
        return status, None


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
    """Waits for `condition`; returns the seconds it took, or None after recording a failure."""
    start = time.monotonic()
    deadline = start + seconds
    while time.monotonic() < deadline:
        try:
            if condition():
                print(f"ok    {label}")
                return time.monotonic() - start
        except (OSError, urllib.error.URLError, KeyError, ValueError, IndexError, StopIteration):
            pass
        time.sleep(0.25)
    print(f"FAIL  {label} (timed out after {seconds} s)")
    failures.append(label)
    return None


def compose(*arguments):
    subprocess.run(["docker", "compose", *arguments], check=True, capture_output=True, timeout=180)


def psql(sql):
    result = subprocess.run(
        ["docker", "compose", "exec", "-T", "postgres", "psql", "-U", "metro", "-d", "core", "-At", "-c", sql],
        check=True, capture_output=True, text=True, timeout=60,
    )
    return result.stdout.strip()


def sign_in(email, password):
    status, body = request("POST", f"{CORE}/api/v1/auth/login", {"email": email, "password": password})
    if status != 200:
        raise SystemExit(f"cannot sign in as {email}: status {status}")
    return {"authorization": f"Bearer {body['access_token']}"}


def passenger_list(query=""):
    status, body = request("GET", f"{WEB}/api/v1/disruptions{query}")
    assert status == 200, status
    return body


def unused_finished_trip():
    """A trip of the active timetable whose last stop was at least two minutes ago and that has no
    live state yet, so the script can run again on the same stack; latest first."""
    used = set(psql("SELECT dated_trip_id FROM live_trips").splitlines())
    found = []
    for date in (now().date(), now().date() - dt.timedelta(days=1)):
        for line in LINES:
            status, body = request("GET", f"{CORE}/api/v1/trips?line={line}&date={date.isoformat()}")
            if status != 200:
                continue
            for trip in body["trips"]:
                last = instant(trip["stop_times"][-1]["expected_at"])
                if last <= now() - dt.timedelta(minutes=2) and trip["dated_trip_id"] not in used:
                    found.append((last, trip))
    if not found:
        raise SystemExit("no finished trip of the active timetable today or yesterday")
    found.sort(key=lambda item: item[0], reverse=True)
    return found[0][1]


def published(disruption_id):
    """(enqueued, published) counts of this disruption's events in the outbox."""
    row = psql(
        f"SELECT count(*), count(published_at) FROM outbox WHERE subject = '{SUBJECT}' "
        f"AND payload->'data'->>'disruption_id' = '{disruption_id}'"
    )
    enqueued, done = row.split("|")
    return int(enqueued), int(done)


def automatic_from_a_stop_event(staff):
    print("-- automatic disruption from a stop event (Story 1, Story 2, SC-002)")
    trip = unused_finished_trip()
    planned, dated = trip["planned_trip_id"], trip["dated_trip_id"]
    first = trip["stop_times"][0]
    recorded = now().replace(microsecond=0)
    delay = int((recorded - instant(first["expected_at"])).total_seconds())
    print(f"trip  {dated}, departure from {first['stop_id']} {delay} s after its scheduled time")
    if delay <= 300:
        not_verified("an automatic disruption", f"the chosen trip is only {delay} s late")
        return
    message = {
        "kind": "stop", "vehicle_id": VEHICLE, "trip_id": dated, "stop_id": first["stop_id"],
        "event": "departure", "recorded_at": stamp(recorded), "sequence": int(time.time() * 1000),
    }
    sent = time.monotonic()
    status, _ = request("POST", f"{GATEWAY}/api/v1/telemetry", message, {"x-device-key": BUS_KEY})
    check("gateway accepts the stop event", status == 202, f"status {status}")
    if status != 202:
        return

    def listed():
        items = passenger_list(f"?trip={planned}")["items"]
        return next(i for i in items if i["origin"] == "automatic" and i["dated_trip_id"] == dated)

    if eventually("the passenger list shows the automatic disruption of that dated trip", listed, 60) is None:
        return
    print(f"evidence  SC-002: {time.monotonic() - sent:.1f} s from the stop event to the list entry "
          "(illustrative target 10 s)")
    item = listed()
    check("its scope is the planned trip", item["scopes"] == [{"kind": "trip", "id": planned}], item["scopes"])
    check("its description is the fixed text", item["description"] == AUTOMATIC_DESCRIPTION)
    check("the passenger body has no delay figure", "delay_seconds" not in item)
    status, body = request(
        "GET", f"{WEB}/api/v1/admin/disruptions?origin=automatic&scope_kind=trip&scope_id={planned}", headers=staff)
    staff_item = next((i for i in (body or {}).get("items", []) if i["id"] == item["id"]), None)
    check("the staff list shows it with the delay applied", status == 200 and staff_item is not None
          and staff_item["delay_seconds"] > 300, f"status {status}")
    eventually("its event is published to NATS", lambda: published(item["id"])[1] >= 1, 30)


def inbox():
    print("-- 008 inbox")
    token = sign_in(PASSENGER, PASSENGER_PASSWORD)
    status, _ = request("GET", f"{WEB}/api/v1/notifications", headers=token)
    if status == 501:
        not_verified("the 008 inbox entry", "notifications answers 501 for its inbox (FR-33) and does "
                     "not consume disruption events yet (FR-34)")
    else:
        not_verified("the 008 inbox entry", f"the inbox answers {status}; this script does not read its "
                     "contract yet")


def created_while_nats_is_down(staff):
    print("-- NATS and notifications stopped (SC-009, NFR-10, NFR-13)")
    started = now()
    compose("stop", "nats", "notifications")
    try:
        body = {
            "kind": "other", "scopes": [{"kind": "line", "id": "S1"}],
            "description": "disruptions_e2e: created while NATS is stopped",
            "starts_at": stamp(now().replace(microsecond=0)), "ends_at": None,
        }
        headers = dict(staff, **{"idempotency-key": str(uuid.uuid4())})
        status, created = request("POST", f"{WEB}/api/v1/admin/disruptions", body, headers)
        check("an operator disruption is created with NATS stopped", status == 201, f"status {status}")
        if status != 201:
            return
        disruption = created["id"]
        check("it is listed to passengers", any(i["id"] == disruption for i in passenger_list("?line=S1")["items"]))
        status, closed = request("POST", f"{WEB}/api/v1/admin/disruptions/{disruption}/close",
                                 {"expected_version": created["version"]}, staff)
        check("it is closed with NATS stopped", status == 200, f"status {status}")
        time.sleep(2)
        enqueued, done = published(disruption)
        check("its two events wait in the outbox", (enqueued, done) == (2, 0), f"{enqueued} enqueued, {done} published")
    finally:
        compose("start", "nats", "notifications")
    eventually(
        "after NATS returns, every disruption event written during the outage is published",
        lambda: psql(f"SELECT count(*) FROM outbox WHERE subject = '{SUBJECT}' AND created_at >= "
                     f"'{stamp(started)}' AND published_at IS NULL") == "0"
        and published(disruption) == (2, 2),
        90,
    )


def main():
    status, _ = request("GET", f"{CORE}/readyz")
    if status != 200:
        raise SystemExit(f"core is not ready (status {status}); start the stack first")
    check("the passenger list answers through passenger-web", isinstance(passenger_list().get("items"), list))
    staff = sign_in(OPERATOR, OPERATOR_PASSWORD)
    automatic_from_a_stop_event(staff)
    inbox()
    created_while_nats_is_down(staff)
    print(f"\n{len(failures)} failed, {len(unverified)} not verified")
    if failures:
        sys.exit(1)
    if unverified:
        sys.exit(2)


if __name__ == "__main__":
    main()
