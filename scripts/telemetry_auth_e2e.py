"""FR-17/43: gateway with real core device registration, revocation and disable.

Run against a seeded development Compose stack after smoke.py. Uses public contracts
only. Creates a temporary bus identity, then disables it; does not change seeded keys.
"""
import os
import uuid
from datetime import datetime, timezone

from auth_e2e import CORE, call, sign_in

GATEWAY = f"http://127.0.0.1:{os.environ.get('GATEWAY_PORT', '8083')}"


def main():
    admin = sign_in("admin@metro.test", "dev-admin-pass")
    vehicle = "gateway-check-" + uuid.uuid4().hex[:12]
    status, _ = call("POST", CORE + "/api/v1/admin/devices", admin,
                     {"id": vehicle, "name": "Gateway auth check", "device_type": "bus"})
    assert status == 201, status
    try:
        path = CORE + f"/api/v1/admin/devices/{vehicle}/keys"
        status, issued = call("POST", path, admin, {})
        assert status == 201, status
        report = {"kind": "position", "vehicle_id": vehicle, "trip_id": None,
                  "lat": 40.2, "lon": -8.4, "sequence": 1,
                  "recorded_at": datetime.now(timezone.utc).isoformat()}

        def send(headers, body=None):
            return call("POST", GATEWAY + "/api/v1/telemetry", headers,
                        report if body is None else body)[0]

        key_headers = {"X-Device-Key": issued["key"]}
        assert send({}) == 401
        assert send({"X-Device-Key": "unknown"}) == 401
        assert send({"X-Device-Key": "dev-validator-key-01"}) == 403
        assert send(admin) == 403
        assert send({**admin, **key_headers}) == 422
        assert send(key_headers, {**report, "vehicle_id": "bus-01"}) == 403
        assert send(key_headers) == 202
        assert send(key_headers) == 202
        status, _ = call("POST", CORE + f"/api/v1/admin/device-keys/{issued['key_id']}/revoke", admin, {})
        assert status == 204, status
        assert send(key_headers) == 401
        status, replacement = call("POST", path, admin, {})
        assert status == 201, status
        replacement_headers = {"X-Device-Key": replacement["key"]}
        assert send(replacement_headers) == 202
        status, _ = call("POST", CORE + f"/api/v1/admin/devices/{vehicle}/disable", admin, {})
        assert status == 204, status
        assert send(replacement_headers) == 401
        print("Gateway authentication E2E passed: roles, identity, replay, revoke, rotate, disable")
    finally:
        # Device history is retained; cleanup is a state change, never a delete.
        status, _ = call("POST", CORE + f"/api/v1/admin/devices/{vehicle}/disable", admin, {})
        assert status == 204, status


if __name__ == "__main__":
    main()
