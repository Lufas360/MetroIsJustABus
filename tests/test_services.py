"""Launch actual binaries and test their HTTP contracts and failure isolation."""
import base64
import hashlib
import hmac
import json
import os
from pathlib import Path
import socket
import subprocess
import time
import unittest
import urllib.error
import urllib.request

# Every non-public core-api route in specs/002-auth-roles-devices/contracts/access-matrix.md.
PROTECTED_ROUTES = (
    ("GET", "/api/v1/auth/me"),
    ("POST", "/api/v1/auth/password"),
    ("POST", "/api/v1/orders"),
    ("GET", "/api/v1/orders/x"),
    ("GET", "/api/v1/tickets"),
    ("GET", "/api/v1/tickets/x/qr"),
    ("DELETE", "/api/v1/tickets/x/renewal"),
    ("POST", "/api/v1/validations"),
    ("POST", "/api/v1/admin/lines"),
    ("POST", "/api/v1/admin/stops"),
    ("POST", "/api/v1/admin/variants"),
    ("POST", "/api/v1/admin/timetables"),
    ("POST", "/api/v1/admin/trips"),
    ("GET", "/api/v1/admin/lines/x"),
    ("PUT", "/api/v1/admin/lines/x"),
    ("POST", "/api/v1/admin/lines/x/retire"),
    ("GET", "/api/v1/admin/stops/x"),
    ("PUT", "/api/v1/admin/stops/x"),
    ("POST", "/api/v1/admin/stops/x/retire"),
    ("GET", "/api/v1/admin/variants/x"),
    ("PUT", "/api/v1/admin/variants/x"),
    ("POST", "/api/v1/admin/variants/x/retire"),
    ("GET", "/api/v1/admin/timetables/x"),
    ("PUT", "/api/v1/admin/timetables/x"),
    ("POST", "/api/v1/admin/timetables/x/retire"),
    ("GET", "/api/v1/admin/trips/x"),
    ("PUT", "/api/v1/admin/trips/x"),
    ("POST", "/api/v1/admin/trips/x/retire"),
    ("GET", "/api/v1/admin/disruptions"),
    ("POST", "/api/v1/admin/disruptions"),
    ("GET", "/api/v1/admin/disruptions/x"),
    ("PUT", "/api/v1/admin/disruptions/x"),
    ("POST", "/api/v1/admin/disruptions/x/close"),
    ("POST", "/api/v1/admin/disruptions/x/dismiss"),
    ("GET", "/api/v1/admin/ticket-types"),
    ("POST", "/api/v1/admin/ticket-types"),
    ("PUT", "/api/v1/admin/ticket-types/x"),
    ("POST", "/api/v1/admin/tickets/search"),
    ("POST", "/api/v1/admin/tickets/x/void"),
    ("GET", "/api/v1/admin/validations"),
    ("GET", "/api/v1/admin/occupancy"),
    # 012 (OCC-019): every occupancy staff route, the capacity routes and the report.
    ("GET", "/api/v1/admin/occupancy/trips/x"),
    ("GET", "/api/v1/admin/occupancy/report"),
    ("GET", "/api/v1/admin/devices/x/capacity"),
    ("PUT", "/api/v1/admin/devices/x/capacity"),
    ("GET", "/api/v1/admin/audit"),
    ("GET", "/api/v1/admin/staff"),
    ("POST", "/api/v1/admin/staff"),
    ("POST", "/api/v1/admin/staff/x/disable"),
    ("POST", "/api/v1/admin/staff/x/password"),
    ("GET", "/api/v1/admin/devices"),
    ("POST", "/api/v1/admin/devices"),
    ("POST", "/api/v1/admin/devices/x/disable"),
    ("POST", "/api/v1/admin/devices/x/keys"),
    ("POST", "/api/v1/admin/device-keys/x/revoke"),
    ("POST", "/internal/v1/device-keys/verify"),
)

# The committed development default of AUTH_SESSION_SECRET (services/core-api/src/bootstrap.rs).
DEV_SESSION_SECRET = b"dev-only-session-secret-do-not-use-in-production"


def b64(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def session_token(secret, role="admin", exp_offset=3600):
    """HS256 session token as the contract describes it, signed with `secret`."""
    now = int(time.time())
    header = b64(json.dumps({"alg": "HS256", "typ": "JWT"}).encode())
    claims = {
        "iss": "metro-core",
        "sub": "6f0c1a52-27c1-4d5b-9a8e-0b6a0e7b5f11",
        "role": role,
        "iat": now,
        "exp": now + exp_offset,
        "ver": 1,
    }
    payload = b64(json.dumps(claims).encode())
    signature = hmac.new(secret, f"{header}.{payload}".encode(), hashlib.sha256).digest()
    return f"{header}.{payload}.{b64(signature)}"


def call(method, url, headers=None, body=b""):
    """Returns (status, headers, parsed JSON body or None)."""
    request = urllib.request.Request(url, method=method, headers=headers or {}, data=body or None)
    try:
        with urllib.request.urlopen(request, timeout=5) as response:
            status, response_headers, raw = response.status, response.headers, response.read()
    except urllib.error.HTTPError as error:
        status, response_headers, raw = error.code, error.headers, error.read()
    try:
        return status, response_headers, json.loads(raw)
    except ValueError:
        return status, response_headers, None


RUST_SERVICES = ("core-api", "notifications", "telemetry-gateway", "bus-simulator", "payment-mock")


class ServicesTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.processes = {}
        cls.urls = {}
        root = Path(__file__).resolve().parents[1]
        target = Path(os.environ.get("CARGO_TARGET_DIR", root / "target"))
        for name in RUST_SERVICES:
            with socket.socket() as listener:
                listener.bind(("127.0.0.1", 0))
                port = listener.getsockname()[1]
            process = subprocess.Popen(
                [str(target / "debug" / (name + (".exe" if os.name == "nt" else "")))],
                env={
                    **os.environ,
                    "BIND_ADDRESS": f"127.0.0.1:{port}",
                    "DATABASE_URL": "postgres://metro:metro@127.0.0.1:1/core",
                    "NATS_URL": "nats://127.0.0.1:1",
                    "GATEWAY_URL": "http://127.0.0.1:1",
                    "CORE_API_URL": "http://127.0.0.1:1",
                },
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            cls.addClassCleanup(cls.stop, process)
            cls.processes[name] = process
            cls.urls[name] = f"http://127.0.0.1:{port}"
            for _ in range(100):
                try:
                    with urllib.request.urlopen(cls.urls[name] + "/healthz", timeout=1):
                        break
                except (OSError, urllib.error.URLError):
                    if process.poll() is not None:
                        raise RuntimeError(f"{name} failed to start")
                    time.sleep(0.05)
            else:
                raise RuntimeError(f"{name} never became healthy")

    @staticmethod
    def stop(process):
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=5)

    def test_health_contract_and_unknown_route(self):
        for name, url in self.urls.items():
            with self.subTest(service=name):
                with urllib.request.urlopen(url + "/healthz", timeout=3) as response:
                    self.assertEqual(json.load(response), {"status": "ok", "service": name})
                with self.assertRaises(urllib.error.HTTPError) as error:
                    urllib.request.urlopen(url + "/missing", timeout=3)
                self.assertEqual(error.exception.code, 404)

    def test_gateway_fails_closed_without_core_and_a_warm_device_cache(self):
        """FR-17: a configured development key does not bypass core verification."""
        body = json.dumps({
            "kind": "position", "vehicle_id": "bus-01", "trip_id": None,
            "lat": 40.2, "lon": -8.4, "sequence": 1,
            "recorded_at": "2026-01-01T00:00:00Z",
        }).encode()
        for headers in ({}, {"X-Device-Key": "dev-key-01"}):
            status, response_headers, response = call(
                "POST", self.urls["telemetry-gateway"] + "/api/v1/telemetry",
                {"Content-Type": "application/json", **headers}, body,
            )
            self.assertEqual(status, 401)
            self.assertEqual(response["error"], "unauthenticated")
            self.assertEqual(response_headers["WWW-Authenticate"], "Bearer")

    def test_core_starts_without_dependencies_and_reports_not_ready(self):
        with self.assertRaises(urllib.error.HTTPError) as error:
            urllib.request.urlopen(self.urls["core-api"] + "/readyz", timeout=5)
        self.assertEqual(error.exception.code, 503)
        body = json.load(error.exception)
        self.assertEqual(body["checks"], {"database": "unavailable", "nats": "unavailable"})

    def test_the_passenger_occupancy_route_is_served_not_scaffolded(self):
        # 012 (OCC-009, research R8): it was the last public scaffold. A malformed id is 404
        # without touching the database; a well-formed one answers 503 occupancy_unavailable
        # here, never an invented level. Scaffold naming stays checked in access_matrix.rs.
        base = self.urls["core-api"] + "/api/v1/trips/"
        status, _, body = call("GET", base + "x/occupancy")
        self.assertEqual((status, body["error"]), (404, "not_found"))
        status, headers, body = call("GET", base + "S1-out.wd.1@2026-11-16/occupancy")
        self.assertEqual((status, body["error"]), (503, "occupancy_unavailable"))
        self.assertEqual(headers["Retry-After"], "3")
        self.assertNotIn("level", body)

    def test_the_live_stream_is_served_not_scaffolded(self):
        # 004: /api/v1/live is served since Miguel approved its row (LIV-012). Without a
        # database its hub never loads, so it answers 503, never the 501 scaffold.
        status, headers, body = call("GET", self.urls["core-api"] + "/api/v1/live")
        self.assertEqual((status, body["error"]), (503, "live_unavailable"))
        self.assertEqual(headers["Retry-After"], "3")

    def test_protected_routes_are_401_without_credentials_and_never_200(self):
        # PostgreSQL is unreachable here: protected routes must fail closed (AUTH-008, AUTH-018).
        for method, path in PROTECTED_ROUTES:
            with self.subTest(route=f"{method} {path}"):
                status, headers, body = call(method, self.urls["core-api"] + path)
                self.assertEqual(status, 401)
                self.assertEqual(headers["WWW-Authenticate"], "Bearer")
                self.assertEqual(body["error"], "unauthenticated")

    def test_unverifiable_tokens_are_401_on_every_protected_route(self):
        wrong_secret = session_token(b"some-other-secret-that-is-32-bytes-long!")
        expired = session_token(DEV_SESSION_SECRET, exp_offset=-7200)
        for token in (wrong_secret, expired, "not-a-jwt", "a.b.c"):
            for method, path in PROTECTED_ROUTES:
                if path.startswith("/internal/"):
                    continue
                with self.subTest(route=f"{method} {path}", token=token[:12]):
                    status, _, body = call(
                        method,
                        self.urls["core-api"] + path,
                        {"Authorization": f"Bearer {token}"},
                    )
                    self.assertEqual(status, 401)
                    self.assertEqual(body["error"], "unauthenticated")

    def test_a_valid_session_fails_closed_when_the_database_is_down(self):
        # The token verifies (it is signed with the development default), but the account
        # cannot be read, so the request must not pass (AUTH-018).
        token = session_token(DEV_SESSION_SECRET, role="admin")
        # One route per access rule; each waits for the database pool's 3 s acquire timeout.
        sample = (
            ("GET", "/api/v1/auth/me"),
            ("POST", "/api/v1/orders"),
            ("POST", "/api/v1/admin/lines"),
            ("GET", "/api/v1/admin/staff"),
            ("GET", "/api/v1/admin/audit"),
        )
        for method, path in sample:
            with self.subTest(route=f"{method} {path}"):
                status, _, body = call(
                    method,
                    self.urls["core-api"] + path,
                    {"Authorization": f"Bearer {token}"},
                )
                self.assertEqual(status, 503)
                self.assertEqual(body["error"], "database_unavailable")

    def test_a_device_key_fails_closed_when_the_database_is_down(self):
        status, _, body = call(
            "POST", self.urls["core-api"] + "/api/v1/validations", {"X-Device-Key": "dev-key-01"}
        )
        self.assertEqual((status, body["error"]), (503, "database_unavailable"))

    def test_public_routes_are_unchanged(self):
        status, _, _ = call("GET", self.urls["core-api"] + "/healthz")
        self.assertEqual(status, 200)
        for path in (
            "/api/v1/lines",
            "/api/v1/lines/S1",
            "/api/v1/stops",
            "/api/v1/stops/x",
            "/api/v1/trips?line=S1&date=2026-11-10",
            "/api/v1/trips/x?date=2026-11-10",
            "/api/v1/network/sources",
            # 004: vehicles and trips are read from stored state (LIV-001, LIV-013).
            "/api/v1/vehicles",
            "/api/v1/live/trips",
            "/api/v1/live/trips/x",
        ):
            with self.subTest(path=path):
                status, _, body = call("GET", self.urls["core-api"] + path)
                self.assertEqual(status, 503)  # network data needs the database, as before
                self.assertEqual(body["error"], "database_unavailable")

    def test_an_invalid_active_timetable_stops_the_process(self):
        root = Path(__file__).resolve().parents[1]
        target = Path(os.environ.get("CARGO_TARGET_DIR", root / "target"))
        process = subprocess.run(
            [str(target / "debug" / "core-api")],
            env={
                **os.environ,
                "ACTIVE_TIMETABLE": "weekly",
                "BIND_ADDRESS": "127.0.0.1:0",
                "DATABASE_URL": "postgres://metro:metro@127.0.0.1:1/core",
                "NATS_URL": "nats://127.0.0.1:1",
            },
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=10,
        )
        self.assertNotEqual(process.returncode, 0)

    @unittest.skipUnless(os.environ.get("DATABASE_URL"), "needs a PostgreSQL DATABASE_URL")
    def test_the_process_serves_the_configured_timetable(self):
        root = Path(__file__).resolve().parents[1]
        target = Path(os.environ.get("CARGO_TARGET_DIR", root / "target"))
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        process = subprocess.Popen(
            [str(target / "debug" / "core-api")],
            env={
                **os.environ,
                "ACTIVE_TIMETABLE": "derived",
                "BIND_ADDRESS": f"127.0.0.1:{port}",
                "NATS_URL": "nats://127.0.0.1:1",
            },
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        self.addCleanup(self.stop, process)
        url = f"http://127.0.0.1:{port}/api/v1/network/sources"
        deadline = time.monotonic() + 90
        status, body = None, None
        while time.monotonic() < deadline and status != 200:
            self.assertIsNone(process.poll(), "core-api exited")
            try:
                status, _, body = call("GET", url)
            except OSError:
                status = None
            if status != 200:
                time.sleep(0.2)
        self.assertEqual(status, 200, body)
        self.assertEqual(body["active_timetable"], "derived")

    @unittest.skipUnless(os.environ.get("DATABASE_URL"), "needs a PostgreSQL DATABASE_URL")
    def test_live_routes_answer_without_nats(self):
        # 004 (LIV-016): with PostgreSQL but no NATS, browsing, the vehicle list and the trip list
        # answer, and the live stream answers 200 text/event-stream, or 503 until its hub has loaded.
        root = Path(__file__).resolve().parents[1]
        target = Path(os.environ.get("CARGO_TARGET_DIR", root / "target"))
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        process = subprocess.Popen(
            [str(target / "debug" / "core-api")],
            env={**os.environ, "BIND_ADDRESS": f"127.0.0.1:{port}", "NATS_URL": "nats://127.0.0.1:1"},
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        self.addCleanup(self.stop, process)
        base = f"http://127.0.0.1:{port}/api/v1"
        deadline = time.monotonic() + 90
        status = None
        while time.monotonic() < deadline and status != 200:
            self.assertIsNone(process.poll(), "core-api exited")
            try:
                status, _, _ = call("GET", base + "/lines")
            except OSError:
                status = None
            if status != 200:
                time.sleep(0.2)
        self.assertEqual(status, 200, "lines answer without NATS")
        status, _, body = call("GET", base + "/vehicles")
        self.assertEqual(status, 200)
        self.assertIsInstance(body, list)
        status, _, body = call("GET", base + "/live/trips")
        self.assertEqual(status, 200)
        self.assertIsInstance(body, list)
        # 012 (OCC-009, research R8): the passenger occupancy route answers from the database
        # without NATS; a well-formed id of a trip that is not active has no level.
        status, _, body = call("GET", base + "/trips/S1-out.wd.1@2026-11-16/occupancy")
        self.assertEqual(status, 200, body)
        self.assertEqual((body["active"], body["level"]), (False, None))
        status, _, _ = call("GET", base + "/trips/x/occupancy")
        self.assertEqual(status, 404)
        request = urllib.request.Request(base + "/live")
        try:
            with urllib.request.urlopen(request, timeout=5) as response:
                status, kind = response.status, response.headers["Content-Type"]
        except urllib.error.HTTPError as error:
            status, kind = error.code, error.headers["Content-Type"]
        self.assertIn(status, (200, 503))
        if status == 200:
            self.assertTrue(kind.startswith("text/event-stream"))

    def test_internal_routes_are_not_proxied_by_nginx(self):
        # The device-key verify endpoint is internal (research R5): the web proxy forwards
        # /api/ and nothing else, and it overwrites X-Forwarded-For (research R7).
        config = (Path(__file__).resolve().parents[1] / "web" / "nginx.conf").read_text()
        proxied = []
        for block in config.split("location ")[1:]:
            header, _, body = block.partition("{")
            if "proxy_pass" in body.split("}")[0]:
                proxied.append(header.strip())
                self.assertIn("proxy_set_header X-Forwarded-For $remote_addr;", body.split("}")[0])
        self.assertEqual(proxied, ["~ ^/api/v1/(notifications|subscriptions)", "/api/"])
        self.assertNotIn("$proxy_add_x_forwarded_for", config)

    def test_notification_routes_require_a_session(self):
        base = self.urls["notifications"]
        requests = [
            ("GET", "/api/v1/subscriptions", None),
            ("POST", "/api/v1/subscriptions", json.dumps({"target_kind": "line", "target_id": "U1"}).encode()),
            ("DELETE", "/api/v1/subscriptions/00000000-0000-0000-0000-000000000001", None),
            ("GET", "/api/v1/notifications", None),
            ("POST", "/api/v1/notifications/00000000-0000-0000-0000-000000000001/read", None),
            ("GET", "/api/v1/notifications/stream", None),
        ]
        for method, path, body in requests:
            request = urllib.request.Request(base + path, data=body, method=method)
            if body is not None:
                request.add_header("Content-Type", "application/json")
            with self.assertRaises(urllib.error.HTTPError) as error:
                urllib.request.urlopen(request, timeout=3)
            self.assertEqual(error.exception.code, 401, f"{method} {path}")

    def test_z_notification_failure_does_not_stop_core(self):
        self.stop(self.processes["notifications"])
        with self.assertRaises(urllib.error.URLError):
            urllib.request.urlopen(self.urls["notifications"] + "/healthz", timeout=1)
        with urllib.request.urlopen(self.urls["core-api"] + "/healthz", timeout=3) as response:
            self.assertEqual(response.status, 200)
