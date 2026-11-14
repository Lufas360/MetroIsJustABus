"""Smoke checks for a deployed Compose stack; no third-party Python dependencies.

Default mode checks every service plus two end-to-end paths:
- lines read from PostgreSQL through the nginx proxy (web -> core-api -> database);
- live buses (bus-simulator -> telemetry-gateway -> NATS -> core-api -> web proxy).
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
            "live buses through the telemetry pipeline",
            lambda: any(not v["stale"] for v in get_json(url("WEB_PORT", "/api/v1/vehicles"))),
        )
    print("Deployment smoke checks passed")
