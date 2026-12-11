"""End-to-end checks of passes and renewal against a running Compose stack (feature 011,
quickstart scenarios 1 to 7).

Uses the published contracts (specs/011-passes-renewal/contracts/ and the README's development
credentials) and the Python standard library only. It buys real passes through the payment mock
and drives time by *backdating columns with SQL* and waiting for the renewal job's next run: it
never changes any system clock. A running stack is therefore required, and the database must be
reachable through `psql`; the payment mock and NATS are stopped and started with `docker compose`.

Settings (environment):
  CORE_URL        core-api address (default http://127.0.0.1:$CORE_PORT or :8080)
  PAYMENT_URL     payment mock address (default http://127.0.0.1:$PAYMENT_PORT or :8085)
  PSQL            command that runs one SQL text given as its last argument and prints bare
                  values, default: docker compose exec -T postgres psql -U metro -d core -tA -c
  COMPOSE         the compose command, default: docker compose
  RENEWAL_WAIT    seconds to wait for one renewal job run (default 90; the stack should run with
                  RENEWAL_INTERVAL_SECS=2 and PENDING_STUCK_SECS=5 to make this quick)

Exit code: 0 all checks passed, 1 a check failed, 2 some checks could not be run (reported).
Nothing here says anything about a deployed environment.

    COMPOSE_PROJECT_NAME=metro011 CORE_PORT=18080 PAYMENT_PORT=18085 POSTGRES_PORT=15432 \\
      RENEWAL_INTERVAL_SECS=2 PENDING_STUCK_SECS=5 docker compose up -d --build
    COMPOSE_PROJECT_NAME=metro011 CORE_PORT=18080 PAYMENT_PORT=18085 python3 scripts/passes_e2e.py
"""
import json
import os
import shlex
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid

CORE = os.environ.get("CORE_URL") or f"http://127.0.0.1:{os.environ.get('CORE_PORT', '8080')}"
PAYMENT = os.environ.get("PAYMENT_URL") or f"http://127.0.0.1:{os.environ.get('PAYMENT_PORT', '8085')}"
PSQL = shlex.split(os.environ.get("PSQL") or "docker compose exec -T postgres psql -U metro -d core -tA -c")
COMPOSE = shlex.split(os.environ.get("COMPOSE") or "docker compose")
WAIT = float(os.environ.get("RENEWAL_WAIT", "90"))
ACCOUNT = ("passenger@metro.test", "dev-passenger-pass")
ADMIN = ("admin@metro.test", "dev-admin-pass")
VALIDATOR_KEY = "dev-validator-key-01"
APPROVED, DECLINED = "4242424242424242", "4000000000000002"

failures = []
unverified = []


def call(method, path, headers=None, body=None, base=None):
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request((base or CORE) + path, data=data, method=method, headers=headers or {})
    if data is not None:
        request.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(request, timeout=20) as response:
            status, raw = response.status, response.read()
    except urllib.error.HTTPError as error:
        status, raw = error.code, error.read()
    except (urllib.error.URLError, OSError) as error:
        return 0, None, str(error)
    try:
        return status, json.loads(raw) if raw else None, raw.decode("utf-8", "replace")
    except ValueError:
        return status, None, raw.decode("utf-8", "replace")


def check(description, condition, detail=""):
    print(("ok    " if condition else "FAIL  ") + description + ("" if condition else f"  [{detail}]"))
    if not condition:
        failures.append(description)


def sql(text):
    result = subprocess.run(PSQL + [text], capture_output=True, text=True)
    if result.returncode != 0:
        sys.exit(f"psql failed: {result.stderr.strip()}")
    return result.stdout.strip()


def compose(*args):
    return subprocess.run(COMPOSE + list(args), capture_output=True, text=True).returncode == 0


def wait_for(query, expected, timeout=None):
    """Polls `query` until it prints `expected`; returns the last value."""
    deadline = time.time() + (timeout or WAIT)
    value = sql(query)
    while value != expected and time.time() < deadline:
        time.sleep(1)
        value = sql(query)
    return value


def sign_in(account=None):
    email, password = account or ACCOUNT
    status, body, _ = call("POST", "/api/v1/auth/login", body={"email": email, "password": password})
    if status != 200 or not body or "access_token" not in body:
        sys.exit(f"cannot sign in: {status} {body}")
    return {"Authorization": "Bearer " + body["access_token"]}


def new_validator_on_new_bus(admin):
    """Registers a bus and a validator linked to it; returns the validator's device key."""
    suffix = uuid.uuid4().hex[:8]
    bus, validator = f"e2e-bus-{suffix}", f"e2e-validator-{suffix}"
    status, _, text = call("POST", "/api/v1/admin/devices", admin, {"id": bus, "name": "End-to-end bus", "device_type": "bus"})
    if status != 201:
        sys.exit(f"cannot register a bus: {status} {text}")
    body = {"id": validator, "name": "End-to-end validator", "device_type": "validator", "bus_id": bus}
    status, _, text = call("POST", "/api/v1/admin/devices", admin, body)
    if status != 201:
        sys.exit(f"cannot register a validator: {status} {text}")
    status, key, text = call("POST", f"/api/v1/admin/devices/{validator}/keys", admin)
    if status != 201 or not key:
        sys.exit(f"cannot issue a key: {status} {text}")
    return key["key"]


def buy(passenger, type_id, card):
    headers = dict(passenger, **{"Idempotency-Key": str(uuid.uuid4())})
    status, body, text = call("POST", "/api/v1/orders", headers, {"ticket_type_id": type_id, "card_number": card})
    if status not in (200, 201) or not body or body.get("state") != "issued":
        sys.exit(f"cannot buy {type_id}: {status} {text}")
    return body["ticket_id"]


def backdate_period(ticket, seconds=5):
    """Makes the first period of a monthly pass end `seconds` ago, so a charge is due."""
    sql(
        f"UPDATE pass_renewals SET period_end = now() - interval '{seconds} seconds', "
        f"next_attempt_at = now() - interval '{seconds} seconds' WHERE ticket_id = '{ticket}'; "
        f"UPDATE tickets SET valid_until = now() - interval '{seconds} seconds' WHERE id = '{ticket}'"
    )


def pass_row(ticket):
    return sql(
        "SELECT status || '|' || period_no || '|' || attempt || '|' || renewal_enabled || '|' || "
        f"coalesce(card_number, '-') FROM pass_renewals WHERE ticket_id = '{ticket}'"
    )


def events(ticket):
    return sql(
        "SELECT coalesce(string_agg(payload->'data'->>'outcome' || ':' || (payload->'data'->>'attempt'), ',' "
        "ORDER BY created_at, id), '') FROM outbox WHERE subject = 'core.v1.pass.renewal' "
        f"AND payload->'data'->>'ticket_id' = '{ticket}'"
    )


def main():
    ready, _, _ = call("GET", "/api/v1/ticket-types")
    if ready != 200 or sql("SELECT 1") != "1":
        print("the stack is not reachable (core-api or the database): nothing was verified")
        sys.exit(2)
    passenger = sign_in()
    print(f"core-api at {CORE}, payment mock at {PAYMENT}\n")

    print("scenario 1: buy passes")
    status, types, _ = call("GET", "/api/v1/ticket-types")
    prices = {t["id"]: t["price_cents"] for t in types or []}
    check("the types and prices are listed", prices == {"single-ride": 150, "3-day-pass": 600, "monthly-pass": 3000}, str(prices))
    three_day = buy(passenger, "3-day-pass", APPROVED)
    monthly = buy(passenger, "monthly-pass", APPROVED)
    status, tickets, text = call("GET", "/api/v1/tickets", passenger)
    by_id = {t["ticket_id"]: t for t in tickets or []}
    check("the 3-day pass has a valid_until and no renewal",
          three_day in by_id and "valid_until" in by_id[three_day] and "renewal" not in by_id[three_day], text)
    renewal = (by_id.get(monthly) or {}).get("renewal") or {}
    check("the monthly pass renews and shows its state",
          renewal.get("enabled") is True and renewal.get("status") == "active" and renewal.get("attempt") == 0, str(renewal))
    check("no card is in the ticket list", "4242" not in text and "card" not in text, text)

    print("\nscenario 2: a monthly pass renews at the end of its period")
    backdate_period(monthly)
    state = wait_for(f"SELECT status || '|' || period_no FROM pass_renewals WHERE ticket_id = '{monthly}'", "active|2")
    check("one renewal: period 2, active", state == "active|2", state)
    check("one approved attempt of the monthly price",
          sql(f"SELECT state || ':' || amount_cents FROM renewal_attempts WHERE ticket_id = '{monthly}'") == "approved:3000")
    check("one renewed event", events(monthly) == "renewed:1", events(monthly))
    time.sleep(3)
    check("still one charge after more job runs", sql(f"SELECT count(*) FROM renewal_attempts WHERE ticket_id = '{monthly}'") == "1")

    print("\nscenario 3: a declined renewal is retried three times, then the pass expires")
    declined = buy(passenger, "monthly-pass", APPROVED)
    sql(f"UPDATE pass_renewals SET card_number = '{DECLINED}' WHERE ticket_id = '{declined}'")
    backdate_period(declined)
    state = wait_for(f"SELECT status || '|' || attempt FROM pass_renewals WHERE ticket_id = '{declined}'", "grace|1")
    check("attempt 1 declined: the pass is in grace", state == "grace|1", state)
    check("the pass is still valid (valid_until in the future)",
          sql(f"SELECT valid_until > now() FROM tickets WHERE id = '{declined}'") == "t")
    for attempt in (2, 3, 4):
        sql(f"UPDATE pass_renewals SET next_attempt_at = now() - interval '1 second' WHERE ticket_id = '{declined}'")
        state = wait_for(f"SELECT attempt FROM pass_renewals WHERE ticket_id = '{declined}'", str(attempt))
        check(f"retry {attempt} was made", state == str(attempt), state)
    sql(
        f"UPDATE pass_renewals SET grace_ends_at = now() - interval '1 second', "
        f"next_attempt_at = now() - interval '1 second' WHERE ticket_id = '{declined}'; "
        f"UPDATE tickets SET valid_until = now() - interval '1 second' WHERE id = '{declined}'"
    )
    state = wait_for(f"SELECT status || '|' || coalesce(card_number, '-') FROM pass_renewals WHERE ticket_id = '{declined}'", "expired|-")
    check("the pass expired and its card was erased", state == "expired|-", state)
    check("three retry_scheduled events then expired",
          events(declined) == "retry_scheduled:1,retry_scheduled:2,retry_scheduled:3,expired:4", events(declined))

    print("\nscenario 4: cancelling stops all charges")
    cancelled = buy(passenger, "monthly-pass", APPROVED)
    status, _, text = call("DELETE", f"/api/v1/tickets/{cancelled}/renewal", passenger)
    check("cancel answers 204", status == 204, f"{status} {text}")
    status, _, _ = call("DELETE", f"/api/v1/tickets/{cancelled}/renewal", passenger)
    check("cancelling again answers 204", status == 204, status)
    check("the card was erased", pass_row(cancelled).endswith("|false|-"), pass_row(cancelled))
    backdate_period(cancelled)
    state = wait_for(f"SELECT status FROM pass_renewals WHERE ticket_id = '{cancelled}'", "expired")
    check("the pass expired at the end of the paid period", state == "expired", state)
    check("no charge was ever made", sql(f"SELECT count(*) FROM renewal_attempts WHERE ticket_id = '{cancelled}'") == "0")
    check("one expired event", events(cancelled) == "expired:0", events(cancelled))

    print("\nscenario 5: the payment mock is down during a renewal")
    outage = buy(passenger, "monthly-pass", APPROVED)
    if compose("stop", "payment-mock"):
        backdate_period(outage)
        state = wait_for(f"SELECT state FROM renewal_attempts WHERE ticket_id = '{outage}'", "pending")
        check("the attempt is pending and nothing was granted",
              state == "pending" and pass_row(outage).startswith("active|1|"), f"{state} {pass_row(outage)}")
        compose("start", "payment-mock")
        key = sql(f"SELECT id FROM renewal_attempts WHERE ticket_id = '{outage}'")
        time.sleep(8)
        status, _, _ = call("GET", f"/api/v1/charges/{key}", base=PAYMENT)
        state = wait_for(f"SELECT state FROM renewal_attempts WHERE ticket_id = '{outage}'", "failed", 60)
        check("no charge was recorded, so the attempt failed and the pass is in grace",
              state == "failed" and pass_row(outage).startswith("grace|1|"), f"{state} {pass_row(outage)}")
        status, _, _ = call("GET", f"/api/v1/charges/{key}", base=PAYMENT)
        check("the provider still has no charge for that key (never charged twice)", status == 404, status)
    else:
        unverified.append("scenario 5 (stopping payment-mock needs `docker compose`)")

    print("\nscenario 6: validating a pass")
    status, qr, text = call("GET", f"/api/v1/tickets/{three_day}/qr", passenger)
    token = (qr or {}).get("token", "")
    headers = {"X-Device-Key": VALIDATOR_KEY, "Idempotency-Key": str(uuid.uuid4())}
    status, first, text = call("POST", "/api/v1/validations", headers, {"token": token})
    check("a valid 3-day pass is accepted as the first journey",
          status == 200 and first and first.get("result") == "accepted" and first.get("kind") == "first", f"{status} {text}")
    headers = {"X-Device-Key": VALIDATOR_KEY, "Idempotency-Key": str(uuid.uuid4())}
    status, rescan, text = call("POST", "/api/v1/validations", headers, {"token": token})
    check("scanned again on the same bus at once it is the rescan of that journey",
          status == 200 and rescan and rescan.get("result") == "accepted" and rescan.get("kind") == "rescan", f"{status} {text}")
    other_bus_key = new_validator_on_new_bus(sign_in(ADMIN))
    sql(f"UPDATE tickets SET valid_until = now() - interval '1 second' WHERE id = '{three_day}'")
    headers = {"X-Device-Key": other_bus_key, "Idempotency-Key": str(uuid.uuid4())}
    status, expired, text = call("POST", "/api/v1/validations", headers, {"token": token})
    check("after its period, on another bus, it is rejected as expired",
          status == 200 and expired and expired.get("result") == "rejected" and expired.get("reason") == "expired", f"{status} {text}")

    print("\nscenario 7: the event stream is down during a renewal")
    stream = buy(passenger, "monthly-pass", APPROVED)
    if compose("stop", "nats"):
        backdate_period(stream)
        state = wait_for(f"SELECT status || '|' || period_no FROM pass_renewals WHERE ticket_id = '{stream}'", "active|2")
        check("the pass still renewed with the stream down", state == "active|2", state)
        check("its event waits unpublished in the outbox",
              sql("SELECT count(*) FROM outbox WHERE subject = 'core.v1.pass.renewal' AND published_at IS NULL "
                  f"AND payload->'data'->>'ticket_id' = '{stream}'") == "1")
        compose("start", "nats")
        published = wait_for("SELECT count(*) FROM outbox WHERE subject = 'core.v1.pass.renewal' AND published_at IS NULL "
                             f"AND payload->'data'->>'ticket_id' = '{stream}'", "0", 120)
        check("the event was published once the stream was back", published == "0", published)
    else:
        unverified.append("scenario 7 (stopping nats needs `docker compose`)")

    for note in unverified:
        print("not verified: " + note)
    if failures:
        print(f"\n{len(failures)} check(s) failed:")
        for failure in failures:
            print("  - " + failure)
        sys.exit(1)
    if unverified:
        print("\nchecks passed, but some could not be run")
        sys.exit(2)
    print("\nall checks passed")


if __name__ == "__main__":
    main()
