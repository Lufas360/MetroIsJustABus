"""PostgreSQL process tests; opt in with PAYMENT_MOCK_RUN_POSTGRES_TESTS=1."""
import concurrent.futures
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import time
import unittest
import urllib.error
import urllib.request
import uuid


def free_port():
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        return listener.getsockname()[1]


def call(method, url, body=None, timeout_seconds=6):
    request = urllib.request.Request(
        url,
        method=method,
        headers={"Content-Type": "application/json"} if body is not None else {},
        data=json.dumps(body).encode() if body is not None else None,
    )
    try:
        with urllib.request.urlopen(request, timeout=timeout_seconds) as response:
            return response.status, json.loads(response.read())
    except urllib.error.HTTPError as error:
        return error.code, json.loads(error.read())


@unittest.skipUnless(
    os.environ.get("PAYMENT_MOCK_RUN_POSTGRES_TESTS") == "1",
    "set PAYMENT_MOCK_RUN_POSTGRES_TESTS=1 to run isolated PostgreSQL process tests",
)
class PaymentMockPersistenceTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if shutil.which("docker") is None:
            raise RuntimeError("Docker is required for PostgreSQL process tests")

        cls.root = Path(__file__).resolve().parents[1]
        cls.binary = cls.root / "target" / "debug" / "payment-mock"
        if not cls.binary.is_file():
            raise RuntimeError("build payment-mock first with `cargo build -p payment-mock`")
        cls.database_port = free_port()
        cls.service_port = free_port()
        cls.container_name = f"payment-mock-test-{uuid.uuid4().hex[:12]}"
        subprocess.run(
            [
                "docker",
                "create",
                "--name",
                cls.container_name,
                "-e",
                "POSTGRES_USER=metro",
                "-e",
                "POSTGRES_PASSWORD=payment-test",
                "-e",
                "POSTGRES_DB=postgres",
                "-p",
                f"127.0.0.1:{cls.database_port}:5432",
                "postgres:17-alpine",
            ],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        cls.process = None
        cls.base_url = f"http://127.0.0.1:{cls.service_port}"
        cls.database_url = (
            f"postgres://metro:payment-test@127.0.0.1:{cls.database_port}/payment_mock"
        )

    @classmethod
    def tearDownClass(cls):
        cls.stop_service()
        subprocess.run(
            ["docker", "rm", "-f", cls.container_name],
            check=False,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )

    @classmethod
    def stop_service(cls):
        if cls.process is not None and cls.process.poll() is None:
            cls.process.terminate()
            try:
                cls.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                cls.process.kill()
                cls.process.wait(timeout=5)
        cls.process = None

    @classmethod
    def start_service(cls):
        cls.process = subprocess.Popen(
            [str(cls.binary)],
            env={
                **os.environ,
                "BIND_ADDRESS": f"127.0.0.1:{cls.service_port}",
                "DATABASE_URL": cls.database_url,
                "PAYMENT_MOCK_DB_MAX_CONNECTIONS": "1",
            },
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        for _ in range(100):
            if cls.process.poll() is not None:
                raise RuntimeError("payment-mock exited before serving health checks")
            try:
                status, _ = call("GET", f"{cls.base_url}/healthz", timeout_seconds=0.5)
                if status == 200:
                    return
            except (OSError, urllib.error.URLError, TimeoutError):
                time.sleep(0.05)
        raise RuntimeError("payment-mock did not become live")

    def wait_ready(self, expected_status, seconds=30):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            try:
                status, _ = call(
                    "GET", f"{self.base_url}/readyz", timeout_seconds=3
                )
                if status == expected_status:
                    return
            except (OSError, urllib.error.URLError, TimeoutError):
                pass
            time.sleep(0.25)
        self.fail(f"payment-mock did not reach readiness status {expected_status}")

    def database_is_healthy(self):
        return subprocess.run(
            [
                "docker",
                "exec",
                self.container_name,
                "psql",
                "-U",
                "metro",
                "-d",
                "postgres",
                "-Atc",
                "SELECT 1",
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        ).returncode == 0

    def wait_database(self):
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            if self.database_is_healthy():
                return
            time.sleep(0.25)
        self.fail("temporary PostgreSQL did not become available")

    def provision_payment_database(self):
        statement = (
            "SELECT 'CREATE DATABASE payment_mock OWNER metro' "
            "WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'payment_mock')"
        )
        for _ in range(2):
            last_error = ""
            for attempt in range(40):
                create = subprocess.run(
                    [
                        "docker",
                        "exec",
                        self.container_name,
                        "psql",
                        "-U",
                        "metro",
                        "-d",
                        "postgres",
                        "-Atc",
                        statement,
                    ],
                    check=False,
                    capture_output=True,
                )
                if create.returncode != 0:
                    last_error = create.stderr.decode(errors="replace")
                    time.sleep(0.25)
                    continue
                execute = subprocess.run(
                    [
                        "docker",
                        "exec",
                        "-i",
                        self.container_name,
                        "psql",
                        "-U",
                        "metro",
                        "-d",
                        "postgres",
                    ],
                    input=create.stdout,
                    check=False,
                    capture_output=True,
                )
                if execute.returncode == 0:
                    break
                last_error = execute.stderr.decode(errors="replace")
                time.sleep(0.25)
            else:
                self.fail(
                    "idempotent database provisioning failed: "
                    + last_error
                )

    def charge_request(self, card, key=None, description="single ride"):
        return {
            "idempotency_key": str(key or uuid.uuid4()),
            "amount_cents": 150,
            "currency": "EUR",
            "card_number": card,
            "description": description,
        }

    def post(self, payload, timeout_seconds=6):
        return call(
            "POST",
            f"{self.base_url}/api/v1/charges",
            payload,
            timeout_seconds,
        )

    def get_charge(self, key, timeout_seconds=6):
        return call(
            "GET",
            f"{self.base_url}/api/v1/charges/{key}",
            timeout_seconds=timeout_seconds,
        )

    def assert_storage_unavailable(self, response):
        status, body = response
        self.assertEqual(status, 503)
        self.assertEqual(body["error"], "storage_unavailable")

    def test_startup_outage_concurrency_pool_release_restart_and_recovery(self):
        self.addCleanup(self.stop_service)
        self.addCleanup(
            lambda: subprocess.run(
                ["docker", "rm", "-f", self.container_name],
                check=False,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
        )

        self.start_service()
        status, _ = call("GET", f"{self.base_url}/healthz")
        self.assertEqual(status, 200)
        status, _ = call("GET", f"{self.base_url}/readyz")
        self.assertEqual(status, 503)
        self.assert_storage_unavailable(self.post(self.charge_request("4242424242424242")))
        self.assert_storage_unavailable(self.get_charge(uuid.uuid4()))

        subprocess.run(["docker", "start", self.container_name], check=True, stdout=subprocess.DEVNULL)
        self.wait_database()
        self.provision_payment_database()
        self.wait_ready(200)

        invalid_payload = self.charge_request("5555555555554444")
        self.assertEqual(self.post(invalid_payload)[0], 422)
        self.assertEqual(self.get_charge(invalid_payload["idempotency_key"])[0], 404)

        identical = self.charge_request("4242424242424242")
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as executor:
            results = list(executor.map(lambda _: self.post(identical), range(8)))
        self.assertTrue(all(status == 200 for status, _ in results))
        charge_ids = {body["charge_id"] for _, body in results}
        self.assertEqual(len(charge_ids), 1)

        raced_key = uuid.uuid4()
        changed = [
            self.charge_request(
                "4242424242424242", key=raced_key, description=f"ride {index}"
            )
            for index in range(8)
        ]
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as executor:
            race_results = list(executor.map(self.post, changed))
        self.assertEqual(sum(status == 200 for status, _ in race_results), 1)
        self.assertEqual(sum(status == 409 for status, _ in race_results), 7)
        self.assertTrue(
            all(body["error"] == "idempotency_conflict" for status, body in race_results if status == 409)
        )

        timeout_payload = self.charge_request("4000000000000119")
        timeout_key = timeout_payload["idempotency_key"]
        with self.assertRaises((TimeoutError, urllib.error.URLError)):
            self.post(timeout_payload, timeout_seconds=0.3)
        status, _ = self.get_charge(timeout_key)
        self.assertEqual(status, 404)
        self.assertEqual(self.post(self.charge_request("4242424242424242"))[0], 200)

        lost_payload = self.charge_request("4000000000009995")
        lost_key = lost_payload["idempotency_key"]
        with self.assertRaises((TimeoutError, urllib.error.URLError)):
            self.post(lost_payload, timeout_seconds=0.3)
        status, lost_response = self.get_charge(lost_key)
        self.assertEqual(status, 200)
        self.assertEqual(lost_response["status"], "approved")

        approved_payload = self.charge_request("4242424242424242")
        approved_key = approved_payload["idempotency_key"]
        approved_status, approved_response = self.post(approved_payload)
        self.assertEqual(approved_status, 200)

        self.stop_service()
        self.start_service()
        self.wait_ready(200)
        self.assertEqual(self.get_charge(lost_key), (200, lost_response))
        self.assertEqual(self.post(lost_payload), (200, lost_response))
        changed_lost = {**lost_payload, "amount_cents": -1}
        conflict_status, conflict_body = self.post(changed_lost)
        self.assertEqual(conflict_status, 409)
        self.assertEqual(conflict_body["error"], "idempotency_conflict")
        self.assertEqual(self.get_charge(approved_key), (200, approved_response))
        self.assertEqual(self.get_charge(timeout_key)[0], 404)
        changed_timeout = {**timeout_payload, "currency": "USD", "amount_cents": 0}
        conflict_status, conflict_body = self.post(changed_timeout, timeout_seconds=6)
        self.assertEqual(conflict_status, 409)
        self.assertEqual(conflict_body["error"], "idempotency_conflict")
        with self.assertRaises((TimeoutError, urllib.error.URLError)):
            self.post(timeout_payload, timeout_seconds=0.3)

        subprocess.run(["docker", "stop", self.container_name], check=True, stdout=subprocess.DEVNULL)
        self.assert_storage_unavailable(
            self.post(self.charge_request("4242424242424242"), timeout_seconds=8)
        )
        self.assert_storage_unavailable(self.get_charge(lost_key, timeout_seconds=8))
        subprocess.run(["docker", "start", self.container_name], check=True, stdout=subprocess.DEVNULL)
        self.wait_database()
        self.wait_ready(200)
        self.assertEqual(self.get_charge(lost_key), (200, lost_response))


if __name__ == "__main__":
    unittest.main()
