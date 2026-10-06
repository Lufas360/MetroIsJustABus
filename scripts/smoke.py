"""Health probes for deployed containers; no third-party Python dependencies."""
import argparse
import json
import os
import urllib.request


def probe(name, port):
    with urllib.request.urlopen(f"http://127.0.0.1:{port}/healthz", timeout=5) as response:
        assert response.status == 200
        assert json.load(response) == {"status": "ok", "service": name}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--core-only", action="store_true")
    args = parser.parse_args()
    probe("core-api", os.environ.get("CORE_PORT", "8080"))
    if not args.core_only:
        probe("notifications", os.environ.get("NOTIFICATIONS_PORT", "8081"))
        web_port = os.environ.get("WEB_PORT", "8082")
        probe("passenger-web", web_port)
        with urllib.request.urlopen(f"http://127.0.0.1:{web_port}/", timeout=5) as response:
            assert "MetroIsJustABus" in response.read().decode()
    print("Deployment smoke checks passed")
