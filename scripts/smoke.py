"""Smoke checks for a deployed Compose stack; no third-party Python dependencies.

Default mode checks every service plus two end-to-end paths:
- lines read from PostgreSQL through the nginx proxy (web -> core-api -> database);
- live buses during scheduled service (simulator -> gateway -> NATS -> core -> web),
  or an explicitly loaded idle simulator outside service hours.
`--core-only` checks core-api while other components are deliberately stopped.
"""
import argparse
import json
import os
import time
import urllib.error
import urllib.request

SERVICES = {
    "core-api": "CORE_PORT",
    "notifications": "NOTIFICATIONS_PORT",
    "passenger-web": "WEB_PORT",
    "telemetry-gateway": "GATEWAY_PORT",
    "bus-simulator": "SIMULATOR_PORT",
    "payment-mock": "PAYMENT_PORT",
}
DEFAULT_PORTS = {
    "CORE_PORT": "8080",
    "NOTIFICATIONS_PORT": "8081",
    "WEB_PORT": "8082",
    "GATEWAY_PORT": "8083",
    "SIMULATOR_PORT": "8084",
    "PAYMENT_PORT": "8085",
}


def url(variable, path):
    port = os.environ.get(variable, DEFAULT_PORTS[variable])
    return f"http://127.0.0.1:{port}{path}"


def get_json(address):
    with urllib.request.urlopen(address, timeout=5) as response:
        assert response.status == 200, f"{address} returned {response.status}"
        return json.load(response)


def eventually(description, check, timeout=60):
    deadline = time.monotonic() + timeout
    while True:
        try:
            if check():
                return
        except OSError:
            pass
        if time.monotonic() > deadline:
            raise AssertionError(f"Timed out waiting for {description}")
        time.sleep(2)


def telemetry_flow():
    request = urllib.request.Request(
        url("SIMULATOR_PORT", "/api/v1/vehicles"),
        headers={"X-Service-Token": os.environ.get("AUTH_SERVICE_TOKEN", "dev-only-service-token")},
    )
    with urllib.request.urlopen(request, timeout=5) as response:
        fleet = json.load(response)
    if not fleet or any(not bus.get("schedule_loaded") for bus in fleet):
        return False
    active = {bus["vehicle_id"] for bus in fleet if bus["state"] == "running"}
    if not active:
        idle = all(bus["state"] == "idle" for bus in fleet)
        if idle:
            print("No active scheduled trip: verified idle state; live movement is not exercised")
        return idle
    return any(v["vehicle_id"] in active and not v["stale"]
               for v in get_json(url("WEB_PORT", "/api/v1/vehicles")))


def notifications_routed():
    """Any answer from notifications counts; a 404 means the proxy routed elsewhere."""
    try:
        urllib.request.urlopen(url("WEB_PORT", "/api/v1/notifications"), timeout=5)
    except urllib.error.HTTPError as error:
        error.close()
        return error.code not in (404, 502, 504)
    return True


def probe(name, variable):
    assert get_json(url(variable, "/healthz")) == {"status": "ok", "service": name}


def payment_mock_ready():
    try:
        with urllib.request.urlopen(url("PAYMENT_PORT", "/readyz"), timeout=5) as response:
            return response.status == 200
    except urllib.error.HTTPError as error:
        error.close()
        if error.code == 503:
            return False
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--core-only", action="store_true")
    args = parser.parse_args()

    probe("core-api", "CORE_PORT")
    eventually(
        "core-api to read the seeded lines",
        lambda: len(get_json(url("CORE_PORT", "/api/v1/lines"))) == 5,
    )
    if not args.core_only:
        for name, variable in SERVICES.items():
            probe(name, variable)
        eventually(
            "payment-mock PostgreSQL migrations",
            payment_mock_ready,
        )
        with urllib.request.urlopen(url("WEB_PORT", "/"), timeout=5) as response:
            assert "MetroIsJustABus" in response.read().decode()
        assert len(get_json(url("WEB_PORT", "/api/v1/lines"))) == 5
        eventually("web to route notification APIs", notifications_routed)
        eventually(
            "scheduled telemetry, or verified idle state outside service hours",
            telemetry_flow,
        )
    print("Deployment smoke checks passed")
