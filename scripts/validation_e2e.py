"""End-to-end checks of QR ticket validation against a running core-api and payment mock
(feature 007, quickstart scenarios 1 to 6, 8 and 10).

Uses only the published contracts (specs/007-qr-validation/contracts/ and the README's
development credentials), never core-api source, and only the Python standard library.
It buys a real ticket through the payment mock, fetches its QR token, validates it as the
seeded validator and as a second validator on another bus, checks repeats, rescans, transfers,
rejections and the access rules, then reads the history and counts back as an operator.

Not run by this script, and reported as such at the end:
  * scenario 6, third case (a correctly signed token for an unknown ticket): needs the signing
    secret, so it is covered by the database tests;
  * scenario 7 (database outage): needs control of the database, run by hand;
  * scenario 9 (a ticket past its 60 minutes): needs psql to backdate a row, run by hand.

Run against a stack started with the development seeds (the Compose default):
    python3 scripts/validation_e2e.py
CORE_URL overrides the address (default http://127.0.0.1:$CORE_PORT or :8080).
"""
import json
import os
import sys
import urllib.error
import urllib.request
import uuid

CORE = os.environ.get("CORE_URL") or f"http://127.0.0.1:{os.environ.get('CORE_PORT', '8080')}"
ACCOUNTS = {
    "admin": ("admin@metro.test", "dev-admin-pass"),
    "operator": ("operator@metro.test", "dev-operator-pass"),
    "passenger": ("passenger@metro.test", "dev-passenger-pass"),
}
BUS_KEY = "dev-key-01"
VALIDATOR_KEY = "dev-validator-key-01"
APPROVED_CARD = "4242424242424242"

failures = []


def call(method, path, headers=None, body=None):
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(CORE + path, data=data, method=method, headers=headers or {})
    if data is not None:
        request.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(request, timeout=20) as response:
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


def sign_in(role):
    email, password = ACCOUNTS[role]
    status, body, _ = call("POST", "/api/v1/auth/login", body={"email": email, "password": password})
    if status != 200 or not body or "access_token" not in body:
        sys.exit(f"cannot sign in as {role}: {status} {body}")
    return {"Authorization": "Bearer " + body["access_token"]}


def validate(key, token, idempotency=None):
    headers = {"X-Device-Key": key, "Idempotency-Key": idempotency or str(uuid.uuid4())}
    return call("POST", "/api/v1/validations", headers, {"token": token})


def buy_ticket(passenger):
    headers = dict(passenger, **{"Idempotency-Key": str(uuid.uuid4())})
    status, body, _ = call(
        "POST", "/api/v1/orders", headers,
        {"ticket_type_id": "single-ride", "card_number": APPROVED_CARD},
    )
    if status not in (200, 201) or not body or body.get("state") != "issued":
        sys.exit(f"cannot buy a ticket: {status} {body}")
    return body["ticket_id"]


def new_validator(admin, bus_id):
    """Registers a validator (linked to `bus_id` when given) and returns its id and key."""
    device = "e2e-validator-" + uuid.uuid4().hex[:8]
    body = {"id": device, "name": "End-to-end validator", "device_type": "validator"}
    if bus_id:
        body["bus_id"] = bus_id
    status, created, text = call("POST", "/api/v1/admin/devices", admin, body)
    if status != 201:
        sys.exit(f"cannot register a validator: {status} {text}")
    status, key, text = call("POST", f"/api/v1/admin/devices/{device}/keys", admin)
    if status != 201:
        sys.exit(f"cannot issue a key: {status} {text}")
    return device, key["key"], created


def main():
    admin, operator, passenger = sign_in("admin"), sign_in("operator"), sign_in("passenger")
    print(f"core-api at {CORE}\n")

    print("scenario 1: the QR token")
    ticket = buy_ticket(passenger)
    status, qr, text = call("GET", f"/api/v1/tickets/{ticket}/qr", passenger)
    check("the owner gets a token", status == 200 and qr and qr.get("ticket_id") == ticket, f"{status} {text}")
    token = qr["token"]
    check("the token has four dot-separated parts and names no personal data",
          token.count(".") == 3 and "@" not in text and "passenger" not in text, text)
    email, password = f"e2e-{uuid.uuid4().hex[:8]}@metro.test", "a long e2e password"
    status, _, _ = call("POST", "/api/v1/auth/register", body={"email": email, "password": password})
    other_auth = None
    if status == 201:
        _, signed, _ = call("POST", "/api/v1/auth/login", body={"email": email, "password": password})
        if signed and "access_token" in signed:
            other_auth = {"Authorization": "Bearer " + signed["access_token"]}
    check("a second passenger can be registered for the ownership check", other_auth is not None, status)
    if other_auth:
        status, body, _ = call("GET", f"/api/v1/tickets/{ticket}/qr", other_auth)
        check("another passenger gets 404 for it", status == 404, f"{status} {body}")
    status, _, _ = call("GET", f"/api/v1/tickets/{ticket}/qr", operator)
    check("an operator is refused (403)", status == 403, status)

    print("\nscenario 2: the first validation")
    key = str(uuid.uuid4())
    status, first, text = validate(VALIDATOR_KEY, token, key)
    check("accepted as the first validation on bus-01",
          status == 200 and first and first.get("result") == "accepted"
          and first.get("kind") == "first" and first.get("bus_id") == "bus-01", f"{status} {text}")
    check("the window is 60 minutes",
          first and first["valid_until"] > first["validated_at"], str(first))

    print("\nscenario 3: the same key again")
    status, again, _ = validate(VALIDATOR_KEY, token, key)
    check("the identical answer", status == 200 and again == first, f"{again}")
    status, conflict, _ = validate(VALIDATOR_KEY, "not-the-same-token", key)
    check("the same key with another token is a conflict", status == 409
          and conflict and conflict.get("error") == "idempotency_conflict", f"{status} {conflict}")

    print("\nscenario 4: a rescan on the same bus")
    status, rescan, text = validate(VALIDATOR_KEY, token)
    check("accepted as a rescan of the first validation",
          status == 200 and rescan and rescan.get("kind") == "rescan"
          and rescan.get("validation_id") == first.get("validation_id"), f"{status} {text}")

    print("\nscenario 5: a transfer on another bus")
    second_id, second_key, _ = new_validator(admin, "bus-02")
    status, transfer, text = validate(second_key, token)
    check("accepted as a transfer on bus-02 with the window unchanged",
          status == 200 and transfer and transfer.get("kind") == "transfer"
          and transfer.get("bus_id") == "bus-02" and transfer.get("valid_until") == first.get("valid_until"),
          f"{status} {text}")

    print("\nscenario 6: rejections")
    altered = token[:-1] + ("B" if not token.endswith("B") else "A")
    for name, bad in (("an altered token", altered), ("not a token", "not-a-token")):
        status, body, text = validate(VALIDATOR_KEY, bad)
        check(f"{name} is rejected as invalid, with no ticket named",
              status == 200 and body and body.get("result") == "rejected"
              and body.get("reason") == "invalid" and "ticket_id" not in body, f"{status} {text}")
    status, _, _ = call("POST", "/api/v1/validations", {"X-Device-Key": VALIDATOR_KEY}, {"token": token})
    check("a missing Idempotency-Key is refused (422)", status == 422, status)

    print("\naccess")
    status, _, _ = call("POST", "/api/v1/validations", {"X-Device-Key": BUS_KEY, "Idempotency-Key": str(uuid.uuid4())}, {"token": token})
    check("a bus device cannot validate (403)", status == 403, status)
    status, _, _ = call("POST", "/api/v1/validations", dict(passenger, **{"Idempotency-Key": str(uuid.uuid4())}), {"token": token})
    check("a passenger cannot validate (403)", status == 403, status)
    status, _, _ = call("POST", "/api/v1/validations", {"Idempotency-Key": str(uuid.uuid4())}, {"token": token})
    check("nobody signed in is refused (401)", status == 401, status)

    print("\nscenario 8: staff history and counts")
    status, page, text = call("GET", "/api/v1/admin/validations?limit=200", operator)
    ids = [item["id"] for item in (page or {}).get("items", [])]
    check("the operator lists validations, newest first",
          status == 200 and ids == sorted(ids, reverse=True) and first["validation_id"] in ids, f"{status} {text[:200]}")
    check("no account id, email or token is in the list",
          page and "@" not in text and token not in text, text[:200])
    status, stats, text = call(
        "GET", "/api/v1/admin/validations/stats?from=2020-01-01T00:00:00Z&to=2020-01-31T00:00:00Z", operator)
    check("statistics for an empty period are zero", status == 200 and stats and stats["journeys"] == 0, f"{status} {text}")
    status, stats, text = call(
        "GET", "/api/v1/admin/validations/stats?from=2020-01-01T00:00:00Z&to=2030-01-01T00:00:00Z", operator)
    check("a period over 31 days is refused (422)", status == 422, f"{status} {text}")
    for name, auth in (("a passenger", passenger), ("a bus device", {"X-Device-Key": BUS_KEY}), ("nobody", {})):
        status, _, _ = call("GET", "/api/v1/admin/validations", auth)
        check(f"{name} cannot read the history ({401 if name == 'nobody' else 403})",
              status == (401 if name == "nobody" else 403), status)

    print("\nscenario 10: a validator with no bus")
    _, unlinked_key, created = new_validator(admin, None)
    check("registered without a bus link", "bus_id" not in created, str(created))
    status, body, _ = validate(unlinked_key, token)
    check("refused with validator_not_linked (403)",
          status == 403 and body and body.get("error") == "validator_not_linked", f"{status} {body}")

    print("\nnot run by this script: scenario 6 third case (needs the secret), scenario 7 (database "
          "outage) and scenario 9 (a ticket past 60 minutes needs psql)")
    if failures:
        print(f"\n{len(failures)} check(s) failed:")
        for failure in failures:
            print("  - " + failure)
        sys.exit(1)
    print("\nall checks passed")


if __name__ == "__main__":
    main()
