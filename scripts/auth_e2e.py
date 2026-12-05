"""End-to-end authentication checks against a running Compose stack (feature 002, SC-005).

Uses only the published contract (specs/002-auth-roles-devices/contracts/ and the README's
development credentials), never core-api source, and only the Python standard library.
It signs in as each seeded account, calls one route per role and device type, checks that
each caller is allowed on its own routes and refused with 403 elsewhere, and checks that a
bus key is refused on the validator route.

Run after `docker compose up -d --wait` with seeds enabled (the Compose default):
    python3 scripts/auth_e2e.py
"""
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request

CORE = f"http://127.0.0.1:{os.environ.get('CORE_PORT', '8080')}"
WEB = f"http://127.0.0.1:{os.environ.get('WEB_PORT', '8082')}"
SERVICE_TOKEN = os.environ.get("AUTH_SERVICE_TOKEN", "dev-only-service-token")

ACCOUNTS = {
    "passenger": ("passenger@metro.test", "dev-passenger-pass"),
    "operator": ("operator@metro.test", "dev-operator-pass"),
    "admin": ("admin@metro.test", "dev-admin-pass"),
}
KEYS = {"bus": ("bus-01", "dev-key-01"), "validator": ("validator-01", "dev-validator-key-01")}

# One representative route per rule of the access matrix. A caller that is allowed gets any
# answer but 401 or 403 (a scaffold answers 501, a built route its own answer).
PASSENGER_ROUTE = ("GET", "/api/v1/tickets")
OPERATOR_ROUTE = ("GET", "/api/v1/admin/validations")
ADMIN_ROUTE = ("GET", "/api/v1/admin/staff")
VALIDATOR_ROUTE = ("POST", "/api/v1/validations")

failures = []


def call(method, address, headers=None, body=None):
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(address, data=data, method=method, headers=headers or {})
    if data is not None:
        request.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(request, timeout=10) as response:
            status, raw = response.status, response.read()
    except urllib.error.HTTPError as error:
        status, raw = error.code, error.read()
    try:
        return status, json.loads(raw)
    except ValueError:
        return status, None


def check(description, condition, detail=""):
    print(("ok    " if condition else "FAIL  ") + description + ("" if condition else f"  [{detail}]"))
    if not condition:
        failures.append(description)


def route(caller, headers, route_spec):
    method, path = route_spec
    return call(method, CORE + path, headers, {} if method == "POST" else None)


def allowed(status):
    return status not in (401, 403)


def sign_in(email, password):
    status, body = call("POST", CORE + "/api/v1/auth/login", body={"email": email, "password": password})
    assert status == 200, f"sign-in as {email} returned {status}: {body}"
    assert body["token_type"] == "Bearer" and body["expires_in"] == 3600, body
    return {"Authorization": "Bearer " + body["access_token"]}


def docker_output(*command):
    """Output of a `docker compose` command, or None when docker is not available here."""
    try:
        result = subprocess.run(["docker", "compose", *command], capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return result.stdout + result.stderr if result.returncode == 0 else None


def secrets_scan(admin_headers):
    """SC-007: no password or device key outside the one issue response (AUTH-002, AUTH-012)."""
    device_id = f"e2e-bus-{int(time.time())}"
    status, _ = call("POST", CORE + "/api/v1/admin/devices", admin_headers,
                     {"id": device_id, "name": "End-to-end bus", "device_type": "bus"})
    check("admin registers a device", status == 201, status)
    status, issued = call("POST", CORE + f"/api/v1/admin/devices/{device_id}/keys", admin_headers, {})
    check("admin issues a key, shown once", status == 201 and issued["key"].startswith("mk_")
          and len(issued["key"]) == 46, (status, issued))
    key = issued["key"]
    status, body = call("POST", CORE + "/internal/v1/device-keys/verify",
                        {"X-Service-Token": SERVICE_TOKEN}, {"key": key})
    check("the new key verifies as valid for its device",
          body == {"outcome": "valid", "device_id": device_id, "device_type": "bus"}, (status, body))
    status, body = call("GET", CORE + "/api/v1/admin/devices", admin_headers)
    check("the device list shows only a key hint", status == 200 and key not in json.dumps(body), status)
    status, body = call("POST", CORE + f"/api/v1/admin/device-keys/{issued['key_id']}/revoke", admin_headers, {})
    check("admin revokes the key", status == 204, status)
    status, body = call("POST", CORE + "/internal/v1/device-keys/verify",
                        {"X-Service-Token": SERVICE_TOKEN}, {"key": key})
    check("the revoked key verifies as revoked", body and body.get("outcome") == "revoked", (status, body))

    secrets = [password for _, password in ACCOUNTS.values()] + ["not the password", key,
                                                                  KEYS["bus"][1], KEYS["validator"][1]]
    logs = docker_output("logs", "--no-color", "core-api")
    rows = docker_output("exec", "-T", "postgres", "psql", "-U", "metro", "-d", "core", "-At", "-c",
                         "SELECT row_to_json(a)::text FROM accounts a UNION ALL "
                         "SELECT row_to_json(k)::text FROM device_keys k")
    for name, text in (("core-api logs", logs), ("accounts and device_keys rows", rows)):
        if text is None:
            print(f"skip  {name}: docker compose is not available from here")
            continue
        leaked = [secret for secret in secrets if secret in text]
        check(f"no password or device key in the {name}", not leaked, "found: " + ", ".join(
            secret[:6] + "..." for secret in leaked))


def main():
    tokens = {}
    for role, (email, password) in ACCOUNTS.items():
        tokens[role] = sign_in(email, password)
        status, me = call("GET", CORE + "/api/v1/auth/me", tokens[role])
        check(f"{role}: /auth/me reports role {role}", status == 200 and me.get("role") == role, (status, me))

    wrong = call("POST", CORE + "/api/v1/auth/login",
                 body={"email": ACCOUNTS["admin"][0], "password": "not the password"})
    unknown = call("POST", CORE + "/api/v1/auth/login",
                   body={"email": "nobody@metro.test", "password": "not the password"})
    check("wrong password and unknown email: identical 401 invalid_credentials",
          wrong == unknown and wrong[0] == 401 and wrong[1].get("error") == "invalid_credentials", (wrong, unknown))

    # Which callers may use which representative route (admin includes everything operators may).
    matrix = {
        "passenger": {PASSENGER_ROUTE: True, OPERATOR_ROUTE: False, ADMIN_ROUTE: False, VALIDATOR_ROUTE: False},
        "operator": {PASSENGER_ROUTE: False, OPERATOR_ROUTE: True, ADMIN_ROUTE: False, VALIDATOR_ROUTE: False},
        "admin": {PASSENGER_ROUTE: False, OPERATOR_ROUTE: True, ADMIN_ROUTE: True, VALIDATOR_ROUTE: False},
    }
    for role, routes in matrix.items():
        for spec, may in routes.items():
            status, _ = route(role, tokens[role], spec)
            expected = "allowed" if may else "403"
            ok = allowed(status) if may else status == 403
            check(f"{role} on {spec[0]} {spec[1]}: {expected}", ok, status)

    device_headers = {kind: {"X-Device-Key": key} for kind, (_, key) in KEYS.items()}
    check("validator key on the validator route: allowed",
          allowed(route("validator", device_headers["validator"], VALIDATOR_ROUTE)[0]))
    for kind, headers in device_headers.items():
        for spec in (PASSENGER_ROUTE, OPERATOR_ROUTE, ADMIN_ROUTE):
            status, _ = route(kind, headers, spec)
            check(f"{kind} key on {spec[0]} {spec[1]}: 403", status == 403, status)
    status, body = route("bus", device_headers["bus"], VALIDATOR_ROUTE)
    check("bus key on the validator route: 403 forbidden",
          status == 403 and body and body.get("error") == "forbidden", (status, body))

    # Credentials of the wrong kind or none.
    check("no credential on a protected route: 401", route("anon", {}, ADMIN_ROUTE)[0] == 401)
    check("unknown device key: 401", route("anon", {"X-Device-Key": "not-a-key"}, VALIDATOR_ROUTE)[0] == 401)
    status, body = route("both", {**tokens["admin"], **device_headers["bus"]}, ADMIN_ROUTE)
    check("bearer token and device key together: 422 invalid_request",
          status == 422 and body and body.get("error") == "invalid_request", (status, body))

    # The verify endpoint answers other services, with the service token only.
    for kind, (device_id, key) in KEYS.items():
        status, body = call("POST", CORE + "/internal/v1/device-keys/verify",
                            {"X-Service-Token": SERVICE_TOKEN}, {"key": key})
        check(f"verify {kind} key: valid for {device_id}",
              status == 200 and body == {"outcome": "valid", "device_id": device_id, "device_type": kind}, (status, body))
    status, _ = call("POST", CORE + "/internal/v1/device-keys/verify", body={"key": KEYS["bus"][1]})
    check("verify without the service token: 401", status == 401, status)

    # The web proxy forwards /api/ only; the internal endpoint must not be reachable there.
    try:
        status, body = call("POST", WEB + "/internal/v1/device-keys/verify", body={"key": KEYS["bus"][1]})
        check("verify is not reachable through the web proxy",
              not (isinstance(body, dict) and "outcome" in body), (status, body))
    except OSError:
        print("skip  web proxy not reachable on", WEB)

    secrets_scan(tokens["admin"])

    if failures:
        print(f"\n{len(failures)} check(s) failed")
        sys.exit(1)
    print("\nall authentication checks passed")


if __name__ == "__main__":
    main()
