"""Launch actual binaries and test their HTTP contracts and failure isolation."""
import json
import os
from pathlib import Path
import socket
import subprocess
import time
import unittest
import urllib.error
import urllib.request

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
                [str(target / "debug" / name)],
                env={
                    **os.environ,
                    "BIND_ADDRESS": f"127.0.0.1:{port}",
                    "DATABASE_URL": "postgres://metro:metro@127.0.0.1:1/core",
                    "NATS_URL": "nats://127.0.0.1:1",
                    "GATEWAY_URL": "http://127.0.0.1:1",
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

    def test_core_starts_without_dependencies_and_reports_not_ready(self):
        with self.assertRaises(urllib.error.HTTPError) as error:
            urllib.request.urlopen(self.urls["core-api"] + "/readyz", timeout=5)
        self.assertEqual(error.exception.code, 503)
        body = json.load(error.exception)
        self.assertEqual(body["checks"], {"database": "unavailable", "nats": "unavailable"})

    def test_scaffolded_routes_name_their_requirement(self):
        request = urllib.request.Request(self.urls["core-api"] + "/api/v1/orders", method="POST")
        with self.assertRaises(urllib.error.HTTPError) as error:
            urllib.request.urlopen(request, timeout=3)
        self.assertEqual(error.exception.code, 501)
        self.assertEqual(json.load(error.exception)["requirement"], "FR-19")

    def test_z_notification_failure_does_not_stop_core(self):
        self.stop(self.processes["notifications"])
        with self.assertRaises(urllib.error.URLError):
            urllib.request.urlopen(self.urls["notifications"] + "/healthz", timeout=1)
        with urllib.request.urlopen(self.urls["core-api"] + "/healthz", timeout=3) as response:
            self.assertEqual(response.status, 200)
