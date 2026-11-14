"""End-to-end ticket purchase checks against a running Compose stack (feature 006).

Uses only the published contract (specs/006-ticket-purchase/contracts/ and the README's
development credentials), never core-api source, and only the Python standard library. It
exercises the real payment-mock with its test cards: purchase, replay, decline, conflict,
the timeout card, the lost-response card, a provider outage, a NATS outage and a provider
restart after a lost response.

The stack must run with short reconciliation settings, or scenario 7 waits for the defaults:
    PENDING_STUCK_SECS=5 RECONCILE_INTERVAL_SECS=2 docker compose up --build -d --wait
    python3 scripts/purchase_e2e.py

Environment: CORE_PORT (8080), PAYMENT_PORT (8085) and COMPOSE_PROJECT_NAME select the stack.
Scenarios 11 and 12 stop and start containers with `docker compose` and are reported as
SKIPPED, not passed, when docker is not available. Every result is printed as it happens.
"""
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid

CORE = f"http://127.0.0.1:{os.environ.get('CORE_PORT', '8080')}"
PAYMENT = f"http://127.0.0.1:{os.environ.get('PAYMENT_PORT', '8085')}"
PASSENGER = ("passenger@metro.test", "dev-passenger-pass")
OPERATOR = ("operator@metro.test", "dev-operator-pass")

# The 006b test cards (specs/006b-payment-mock/contracts/test-cards.md).
APPROVED = "4242424242424242"
DECLINED = "4000000000000002"
TIMEOUT = "4000000000000119"
RESPONSE_LOST = "4000000000009995"

failures = []
skipped = []


def call(method, address, headers=None, body=None, timeout=20):
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(address, data=data, method=method, headers=headers or {})
    if data is not None:
        request.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            status, raw = response.status, response.read()
    except urllib.error.HTTPError as error:
        status, raw = error.code, error.read()
    except (urllib.error.URLError, TimeoutError) as error:
        return None, str(error)
    try:
        return status, json.loads(raw)
    except ValueError:
        return status, None


def check(description, condition, detail=""):
    print(("ok    " if condition else "FAIL  ") + description + ("" if condition else f"  [{detail}]"))
    if not condition:
        failures.append(description)


def sign_in(credentials):
    status, body = call("POST", CORE + "/api/v1/auth/login",
                        body={"email": credentials[0], "password": credentials[1]})
    assert status == 200, f"sign-in as {credentials[0]} returned {status}: {body}"
    return {"Authorization": "Bearer " + body["access_token"]}


def buy(token, key, card, ticket_type="single-ride"):
    headers = dict(token)
    headers["Idempotency-Key"] = str(key)
    return call("POST", CORE + "/api/v1/orders", headers,
                {"ticket_type_id": ticket_type, "card_number": card})


def order(token, key):
    return call("GET", f"{CORE}/api/v1/orders/{key}", token)


def tickets(token):
    status, body = call("GET", CORE + "/api/v1/tickets?limit=100", token)
    assert status == 200, f"tickets returned {status}: {body}"
    return body


def tickets_of(token, key):
    return [t for t in tickets(token) if t["order_id"] == str(key)]


def charge(key):
    """The provider's own record for the key: (status, body); 404 means no charge."""
    return call("GET", f"{PAYMENT}/api/v1/charges/{key}")


def wait_for(description, predicate, seconds=60, every=1.0):
    deadline = time.time() + seconds
    while time.time() < deadline:
        value = predicate()
        if value:
            return value
        time.sleep(every)
    print(f"      (gave up waiting for: {description})")
    return None


def compose(*arguments):
    """Runs `docker compose`; None when docker or the stack is not available here."""
    command = ["docker", "compose"]
    try:
        result = subprocess.run(command + list(arguments), capture_output=True, text=True,
                                timeout=180)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return result if result.returncode == 0 else None


def events_for(ticket_id):
    """Outbox rows for a ticket, as text; None when docker compose is not available here."""
    result = compose("exec", "-T", "postgres", "psql", "-U", "metro", "-d", "core", "-tAc",
                     "SELECT count(*) FROM outbox WHERE payload->'data'->>'ticket_id' = "
                     f"'{ticket_id}'")
    return result.stdout.strip() if result else None


def main():
    token = sign_in(PASSENGER)
    operator = sign_in(OPERATOR)

    print("== 1. buy with the approved card")
    key1 = uuid.uuid4()
    status, body = buy(token, key1, APPROVED)
    check("approved card is 201 issued, 150 cents EUR",
          status == 201 and body["state"] == "issued" and body["amount_cents"] == 150
          and body["currency"] == "EUR", f"{status} {body}")
    check("the ticket is listed once", len(tickets_of(token, key1)) == 1)
    charge_status, charge_body = charge(key1)
    check("the provider recorded one approved charge",
          charge_status == 200 and charge_body["status"] == "approved", f"{charge_status}")

    print("== 2. replay the same request")
    first_ticket = body["ticket_id"]
    status, again = buy(token, key1, APPROVED)
    check("replay is 200 with the same order and ticket",
          status == 200 and again["ticket_id"] == first_ticket, f"{status} {again}")
    check("still one ticket", len(tickets_of(token, key1)) == 1)
    check("same provider charge", charge(key1)[1].get("charge_id") == charge_body["charge_id"])

    print("== 3. declined card is final for its key")
    key3 = uuid.uuid4()
    status, body = buy(token, key3, DECLINED)
    check("declined is 402 card_declined",
          status == 402 and body["failure_reason"] == "card_declined", f"{status} {body}")
    status, body = buy(token, key3, DECLINED)
    check("replay is the same 402", status == 402 and body["state"] == "failed", f"{status}")
    check("no ticket for the declined order", not tickets_of(token, key3))
    status, body = buy(token, uuid.uuid4(), APPROVED)
    check("a new key with the approved card succeeds", status == 201, f"{status} {body}")

    print("== 4. same key, different content")
    status, body = buy(token, key1, "4242424242420000")
    check("different card last four is 409 idempotency_conflict",
          status == 409 and body["error"] == "idempotency_conflict", f"{status} {body}")
    check("order unchanged", order(token, key1)[1]["state"] == "issued")

    print("== 5. another passenger and the wrong roles")
    status, body = order(operator, key1)
    check("operator is refused on the order lookup", status == 403, f"{status}")
    status, _ = buy(operator, uuid.uuid4(), APPROVED)
    check("operator cannot buy", status == 403, f"{status}")
    status, _ = call("POST", CORE + "/api/v1/orders",
                     {"Idempotency-Key": str(uuid.uuid4())},
                     {"ticket_type_id": "single-ride", "card_number": APPROVED})
    check("no credential is 401", status == 401, f"{status}")

    print("== 7. timeout card (never records, never answers)")
    key7 = uuid.uuid4()
    started = time.time()
    status, body = buy(token, key7, TIMEOUT)
    check("timeout card is 202 pending within the provider timeout",
          status == 202 and body["state"] == "pending" and time.time() - started < 10,
          f"{status} {body}")
    status, body = buy(token, key7, TIMEOUT)
    check("replay is 202 again", status == 202, f"{status}")
    check("the provider has no charge", charge(key7)[0] == 404)
    failed = wait_for("the reconciler to fail the stuck order",
                      lambda: order(token, key7)[1].get("state") == "failed", seconds=90)
    reason = order(token, key7)[1].get("failure_reason")
    check("after the stuck age the order fails as payment_not_recorded",
          bool(failed) and reason == "payment_not_recorded", f"{reason}")
    check("still no charge and no ticket", charge(key7)[0] == 404 and not tickets_of(token, key7))

    print("== 8. response-lost card (recorded, never answered)")
    key8 = uuid.uuid4()
    status, body = buy(token, key8, RESPONSE_LOST)
    check("first call is 202", status == 202, f"{status} {body}")
    check("the provider recorded an approval", charge(key8)[0] == 200)
    # The reconciler may finish it first; either way exactly one ticket must result.
    settled = wait_for("the order to be issued",
                       lambda: order(token, key8)[1].get("state") == "issued", seconds=30)
    if not settled:
        status, body = buy(token, key8, RESPONSE_LOST)
        check("a same-key retry returns the recorded approval", status == 200, f"{status} {body}")
    check("exactly one ticket", len(tickets_of(token, key8)) == 1, f"{len(tickets_of(token, key8))}")

    print("== 12. provider outage")
    key12 = uuid.uuid4()
    if compose("stop", "payment-mock"):
        try:
            status, body = buy(token, key12, APPROVED)
            check("with the provider down the purchase is 202 pending",
                  status == 202 and body["state"] == "pending", f"{status} {body}")
            check("no ticket without a confirmed payment", not tickets_of(token, key12))
            check("core-api stays healthy", call("GET", CORE + "/healthz")[0] == 200)
        finally:
            compose("start", "payment-mock")
        up = wait_for("payment-mock to answer", lambda: call("GET", PAYMENT + "/api/v1/charges/" +
                      str(uuid.uuid4()))[0] == 404, seconds=60)
        check("the provider is back", bool(up))
        status, body = buy(token, key12, APPROVED)
        check("a same-key retry after the outage is issued once",
              status in (200, 201) and body["state"] == "issued", f"{status} {body}")
        check("one ticket for the order", len(tickets_of(token, key12)) == 1)
    else:
        print("SKIP  scenario 12: docker compose is not available to this script")
        skipped.append("12 provider outage")

    print("== 11. NATS outage (events are published after it)")
    key11 = uuid.uuid4()
    if compose("stop", "nats"):
        try:
            status, body = buy(token, key11, APPROVED)
            check("purchase works with NATS down", status == 201 and body["state"] == "issued",
                  f"{status} {body}")
        finally:
            compose("start", "nats")

        def unpublished():
            result = compose("exec", "-T", "postgres", "psql", "-U", "metro", "-d", "core",
                             "-tAc", "SELECT count(*) FROM outbox WHERE published_at IS NULL")
            return None if result is None else int(result.stdout.strip())

        drained = wait_for("the outbox to drain after NATS returned",
                           lambda: unpublished() == 0, seconds=90, every=2.0)
        check("every outbox event was published after NATS returned", bool(drained))
        result = compose("exec", "-T", "postgres", "psql", "-U", "metro", "-d", "core", "-tAc",
                         "SELECT count(*) FROM outbox WHERE payload->'data'->>'ticket_id' = "
                         f"'{body['ticket_id']}'")
        count = result.stdout.strip() if result else "?"
        check("exactly one event for the ticket", count == "1", count)
    else:
        print("SKIP  scenario 11: docker compose is not available to this script")
        skipped.append("11 NATS outage")

    print("== 16. response-lost card, then the provider restarts before the lookup")
    key16 = uuid.uuid4()
    status, body = buy(token, key16, RESPONSE_LOST)
    check("first call is 202 pending", status == 202 and body["state"] == "pending",
          f"{status} {body}")
    before_status, before = charge(key16)
    check("the provider recorded an approval before the restart",
          before_status == 200 and before.get("status") == "approved", f"{before_status} {before}")
    if compose("stop", "payment-mock"):
        try:
            state_down = order(token, key16)[1].get("state")
        finally:
            compose("start", "payment-mock")
        # The reconciler could have issued the ticket before the provider went down; then the
        # lookup did not follow the restart and this scenario proves nothing about it.
        if state_down == "issued":
            print("      (issued before the provider stopped: not a restart-then-lookup run)")
            skipped.append("16 restart then lookup: the order was issued before the provider stopped")
        check("the order is not failed while the provider is down", state_down != "failed",
              f"{state_down}")
        up = wait_for("payment-mock to answer", lambda: call("GET", PAYMENT + "/api/v1/charges/" +
                      str(uuid.uuid4()))[0] == 404, seconds=90)
        check("the provider is back", bool(up))
        after_status, after = charge(key16)
        check("the same approved charge is found after the restart",
              after_status == 200 and after.get("charge_id") == before.get("charge_id"),
              f"{after_status} {after}")
        settled = wait_for("the order to be issued after the restart",
                           lambda: order(token, key16)[1].get("state") == "issued", seconds=90)
        final = order(token, key16)[1]
        check("the order is issued, not failed", bool(settled) and final.get("state") == "issued",
              f"{final}")
        status, body = buy(token, key16, RESPONSE_LOST)
        check("a same-key replay is 200 with the same ticket",
              status == 200 and body.get("ticket_id") == final.get("ticket_id"), f"{status} {body}")
        check("exactly one ticket for the order", len(tickets_of(token, key16)) == 1,
              f"{len(tickets_of(token, key16))}")
        check("the provider still has the same single charge",
              charge(key16)[1].get("charge_id") == before.get("charge_id"))
        count = events_for(final.get("ticket_id"))
        check("exactly one event for the ticket", count == "1", f"{count}")
    else:
        print("SKIP  scenario 16: docker compose is not available to this script")
        skipped.append("16 provider restart after a lost response")

    print()
    if skipped:
        print("SKIPPED (not verified): " + "; ".join(skipped))
    if failures:
        print(f"{len(failures)} check(s) FAILED")
        sys.exit(1)
    print("all executed checks passed")


if __name__ == "__main__":
    main()
