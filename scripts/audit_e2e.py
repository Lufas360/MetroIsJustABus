"""End-to-end checks of the audit log against a running core-api (feature 013, quickstart
scenarios 1 to 5).

Uses only the published contracts (specs/013-audit-and-history/contracts/ and the README's
development credentials), never core-api source, and only the Python standard library.
It acts as the seeded administrator, then reads the log back through
`GET /api/v1/admin/audit` and checks what was recorded: staff changes with their values and
address, a refused change leaving nothing, failed and rate-limited sign-ins stored as one
fingerprint, filters and paging, Lisbon times, and the refusal of everyone who is not an
administrator. Scenario 6 (the table refuses UPDATE, DELETE and TRUNCATE) needs database
access and is run by hand with psql; scenario 7 (database outage) needs control of the
database and is run by hand.

Run against a core-api started with the development seeds (the Compose default):
    python3 scripts/audit_e2e.py
CORE_URL overrides the address (default http://127.0.0.1:$CORE_PORT or :8080).
"""
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request
import uuid
from datetime import datetime, timedelta, timezone

CORE = os.environ.get("CORE_URL") or f"http://127.0.0.1:{os.environ.get('CORE_PORT', '8080')}"
ADMIN_ADDRESS = "198.51.100.23"
ATTACKER_ADDRESS = "198.51.100.77"
ACCOUNTS = {
    "admin": ("admin@metro.test", "dev-admin-pass"),
    "operator": ("operator@metro.test", "dev-operator-pass"),
    "passenger": ("passenger@metro.test", "dev-passenger-pass"),
}
BUS_KEY = "dev-key-01"
VALIDATOR_KEY = "dev-validator-key-01"

failures = []


def call(method, path, headers=None, body=None):
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(CORE + path, data=data, method=method, headers=headers or {})
    if data is not None:
        request.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(request, timeout=15) as response:
            status, raw = response.status, response.read()
    except urllib.error.HTTPError as error:
        status, raw = error.code, error.read()
    try:
        return status, json.loads(raw) if raw else None, raw.decode("utf-8", "replace")
    except ValueError:
        return status, None, raw.decode("utf-8", "replace")


def check(description, condition, detail=""):
    print(("ok    " if condition else "FAIL  ") + description + ("" if condition else f"  [{detail}]"))
    if not condition:
        failures.append(description)


def sign_in(email, password, address=ADMIN_ADDRESS):
    status, body, _ = call(
        "POST",
        "/api/v1/auth/login",
        {"X-Forwarded-For": address},
        {"email": email, "password": password},
    )
    assert status == 200, f"sign-in as {email} returned {status}: {body}"
    return body["access_token"]


def audit(token, **filters):
    query = urllib.parse.urlencode(filters)
    status, body, raw = call(
        "GET", "/api/v1/admin/audit" + ("?" + query if query else ""), {"Authorization": "Bearer " + token}
    )
    return status, body, raw


def all_entries(token, **filters):
    """Every entry matching the filters, following the cursor to the end."""
    items, cursor = [], None
    while True:
        page_filters = dict(filters, limit=100)
        if cursor:
            page_filters["cursor"] = cursor
        status, body, raw = audit(token, **page_filters)
        assert status == 200, f"audit returned {status}: {raw}"
        items.extend(body["items"])
        cursor = body.get("next_cursor")
        if not cursor:
            return items


def admin_action(token, method, path, body=None):
    return call(
        method,
        path,
        {"Authorization": "Bearer " + token, "X-Forwarded-For": ADMIN_ADDRESS},
        body,
    )


def lisbon_offset(instant):
    """The Europe/Lisbon offset in force at `instant` (UTC), or None when tzdata is missing."""
    try:
        from zoneinfo import ZoneInfo

        offset = instant.astimezone(ZoneInfo("Europe/Lisbon")).utcoffset()
    except Exception:
        return None
    sign = "+" if offset >= timedelta(0) else "-"
    total = abs(int(offset.total_seconds()))
    return f"{sign}{total // 3600:02d}:{total % 3600 // 60:02d}"


def parse_utc(text):
    return datetime.fromisoformat(text.replace("Z", "+00:00")).astimezone(timezone.utc)


def main():
    run = uuid.uuid4().hex[:8]
    started = datetime.now(timezone.utc) - timedelta(seconds=2)
    admin = sign_in(*ACCOUNTS["admin"])
    status, me, _ = call("GET", "/api/v1/auth/me", {"Authorization": "Bearer " + admin})
    admin_id = me["id"]

    # 1. A staff change is recorded with its values, its actor and the address.
    device = f"bus-e2e-{run}"
    status, _, _ = admin_action(admin, "POST", "/api/v1/admin/devices", {"id": device, "name": f"E2E {run}", "device_type": "bus"})
    check("1  device registered", status == 201, status)
    status, issued, _ = admin_action(admin, "POST", f"/api/v1/admin/devices/{device}/keys", None)
    check("1  device key issued", status == 201, status)
    key, key_id = issued["key"], issued["key_id"]
    status, _, _ = admin_action(admin, "POST", f"/api/v1/admin/device-keys/{key_id}/revoke")
    check("1  device key revoked", status == 204, status)
    status, _, _ = admin_action(admin, "POST", f"/api/v1/admin/device-keys/{key_id}/revoke")
    check("1  a repeated revoke is still 204", status == 204, status)

    status, body, raw = audit(admin, subject=device)
    registered = [i for i in body["items"] if i["kind"] == "device_registered"]
    check("1  one registration entry for the device", len(registered) == 1, raw)
    if registered:
        entry = registered[0]
        check("1  it names the administrator", entry["actor"].get("id") == admin_id and entry["actor"].get("role") == "admin", entry["actor"])
        check("1  it carries the request address", entry.get("address") == ADMIN_ADDRESS, entry.get("address"))
        check("1  it records the device type and name", entry.get("after") == {"device_type": "bus", "name": f"E2E {run}"}, entry.get("after"))
        check("1  the actor label is the administrator's email", entry["actor"].get("label") == ACCOUNTS["admin"][0], entry["actor"])
    status, body, raw = audit(admin, subject=key_id)
    kinds = sorted(i["kind"] for i in body["items"])
    check("1  the key issue and one revoke are recorded under the key id", kinds == ["device_key_issued", "device_key_revoked"], kinds)
    check("1  the key itself is nowhere in the log", key not in json.dumps(all_entries(admin)))

    # 2. A refused change leaves nothing behind.
    status, _, _ = admin_action(admin, "POST", "/api/v1/admin/devices", {"id": device, "name": "again", "device_type": "bus"})
    check("2  the duplicate registration is refused", status == 409, status)
    status, body, _ = audit(admin, subject=device, kind="device_registered")
    check("2  it left no entry", len(body["items"]) == 1, body)

    # 3. Failed and rate-limited sign-ins are stored as one fingerprint, never the typed text.
    typed = f"E2E.Typo.{run}@Example.org"
    pasted_password = "correct horse battery staple"
    statuses = []
    for _ in range(16):
        status, _, _ = call(
            "POST",
            "/api/v1/auth/login",
            {"X-Forwarded-For": ATTACKER_ADDRESS},
            {"email": typed, "password": pasted_password},
        )
        statuses.append(status)
    check("3  five refusals, then rate limiting", statuses[:5] == [401] * 5 and set(statuses[5:]) == {429}, statuses)
    from_time = started.strftime("%Y-%m-%dT%H:%M:%SZ")
    failed = all_entries(admin, kind="sign_in_failed", **{"from": from_time})
    throttled = all_entries(admin, kind="sign_in_throttled", **{"from": from_time})
    fingerprints = {i["actor"]["id"] for i in failed if i["actor"]["kind"] == "email_fingerprint"}
    mine = [f for f in fingerprints if sum(1 for i in failed if i["actor"]["id"] == f) == 5 and any(t["actor"]["id"] == f for t in throttled)]
    check("3  one fingerprint has five failed entries and a throttled one", len(mine) == 1, (len(fingerprints), len(throttled)))
    if len(mine) == 1:
        fingerprint = mine[0]
        mine_failed = [i for i in failed if i["actor"]["id"] == fingerprint]
        mine_throttled = [i for i in throttled if i["actor"]["id"] == fingerprint]
        check("3  exactly one throttled entry however many refusals followed", len(mine_throttled) == 1, len(mine_throttled))
        check("3  none carries a network address", all("address" not in i for i in mine_failed + mine_throttled))
        check("3  the fingerprint has the documented shape", fingerprint.startswith("email#") and len(fingerprint) == 38, fingerprint)
        check("3  filtering by the fingerprint returns exactly those entries", len(all_entries(admin, actor=fingerprint)) == 6)
    everything = json.dumps(all_entries(admin))
    check("3  the typed email is nowhere in the log", typed.lower() not in everything.lower() and "e2e.typo" not in everything.lower())
    check("3  the pasted password is nowhere in the log", "battery" not in everything.lower())

    # 4. Filters and paging.
    for n in range(60):
        admin_action(admin, "POST", "/api/v1/admin/devices", {"id": f"bus-e2e-{run}-{n:02d}", "name": f"E2E {n}", "device_type": "bus"})
    everyone = all_entries(admin)
    ids = [i["id"] for i in everyone]
    check("4  the log is newest first, once each", ids == sorted(set(ids), reverse=True), ids[:5])
    paged, cursor, pages = [], None, 0
    while True:
        extra = {"limit": 20}
        if cursor:
            extra["cursor"] = cursor
        status, body, raw = audit(admin, **extra)
        assert status == 200, raw
        paged.extend(i["id"] for i in body["items"])
        pages += 1
        cursor = body.get("next_cursor")
        if not cursor or pages > 100:
            break
    check("4  paging by 20 returns the same entries as one long read", paged == ids and pages >= 4, (len(paged), len(ids), pages))
    target = next(i for i in everyone if i["kind"] == "device_registered" and i["subject"]["id"] == device)
    moment = parse_utc(target["occurred_at"])
    window = {"from": (moment - timedelta(seconds=1)).strftime("%Y-%m-%dT%H:%M:%SZ"), "to": (moment + timedelta(seconds=1)).strftime("%Y-%m-%dT%H:%M:%SZ")}
    inside = all_entries(admin, subject=device, **window)
    check("4  a time range around one action finds it", any(i["id"] == target["id"] for i in inside), len(inside))
    outside = all_entries(admin, subject=device, **{"to": (moment - timedelta(seconds=1)).strftime("%Y-%m-%dT%H:%M:%SZ")})
    check("4  a range before it does not", all(i["id"] != target["id"] for i in outside))
    expected = lisbon_offset(moment)
    if expected:
        check("4  the local time carries the Lisbon offset", target["occurred_at_local"].endswith(expected), (target["occurred_at_local"], expected))
    else:
        print("skip  4  Lisbon offset (no tzdata in this Python)")
    status, body, _ = audit(admin, kind="made_up")
    check("4  an unknown kind is refused naming the parameter", status == 422 and "kind" in body.get("message", ""), body)
    status, body, _ = audit(admin, to="2026-01-01T00:00:00Z", **{"from": "2026-02-01T00:00:00Z"})
    check("4  to before from is refused", status == 422, status)
    status, body, _ = audit(admin, subject="no-such-subject-" + run)
    check("4  a filter that matches nothing is an empty page", status == 200 and body["items"] == [], body)

    # 5. Nobody but an administrator reads it.
    refusals = {}
    for name in ("operator", "passenger"):
        token = sign_in(*ACCOUNTS[name], address=ADMIN_ADDRESS)
        status, body, raw = audit(token)
        refusals[name] = (status, raw)
        check(f"5  {name} is refused with 403", status == 403 and "items" not in (body or {}), status)
    for name, key_value in (("bus device", BUS_KEY), ("validator device", VALIDATOR_KEY)):
        status, body, _ = call("GET", "/api/v1/admin/audit", {"X-Device-Key": key_value})
        check(f"5  {name} is refused with 403", status == 403, status)
    status, body, _ = call("GET", "/api/v1/admin/audit")
    check("5  no credential is 401", status == 401, status)
    check("5  the refusals of operator and passenger are identical", refusals["operator"] == refusals["passenger"], refusals)

    print()
    if failures:
        print(f"{len(failures)} check(s) failed:")
        for description in failures:
            print("  - " + description)
        return 1
    print("all audit checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
