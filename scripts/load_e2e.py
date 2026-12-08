"""NFR-12 closed-loop passenger and bus workload for feature 015."""

from __future__ import annotations

import argparse
import os
import threading
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from typing import Any
from urllib.parse import urlparse

import failure_load_common as harness

CORE = os.environ.get("CORE_URL", f"http://127.0.0.1:{os.environ.get('CORE_PORT', '8080')}")
GATEWAY = f"http://127.0.0.1:{os.environ.get('GATEWAY_PORT', '8083')}"
APPROVED_CARD = "4242424242424242"
ADMIN = ("admin@metro.test", "dev-admin-pass")
WORKERS = 100
BUS_COUNT = 35
BUS_INTERVAL_SECONDS = 5
WARMUP_SECONDS = 60
MEASURE_SECONDS = 300
MINIMUM_SUCCESSFUL_SAMPLES = 1000
MAXIMUM_ERROR_PERCENT = 1.0
MAXIMUM_POSITION_AGE_SECONDS = 10.0


def local_http_target(url: str) -> bool:
    parsed = urlparse(url)
    return parsed.scheme == "http" and parsed.hostname in {"localhost", "127.0.0.1"}


def target_port(url: str, default: int) -> int:
    return urlparse(url).port or default


class LoadRunner:
    def __init__(self, revision: str, environment: str, report_path: str) -> None:
        self.revision = revision
        self.environment = environment
        self.report_path = report_path
        self.run_id = uuid.uuid4().hex[:16]
        self.started_at = harness.utc_now_iso()
        self.checks: list[dict[str, Any]] = []
        self.users: list[dict[str, Any]] = []
        self.buses: list[dict[str, Any]] = []
        self.samples = {"read": [], "validation": [], "purchase": []}
        self.attempted = {"read": 0, "validation": 0, "purchase": 0}
        self.failed = {"read": 0, "validation": 0, "purchase": 0}
        self.total_attempted = 0
        self.total_failed = 0
        self.mix_index = 0
        self.mix_lock = threading.Lock()
        self.result_lock = threading.Lock()
        self.bus_send_times: dict[str, list[float]] = {}
        self.bus_send_failures = 0
        self.bus_send_failure_lock = threading.Lock()
        self.max_position_age: float | None = None
        self.position_missing = False
        self.position_invalid_samples = 0

    def add(
        self,
        check_id: str,
        success: bool | None,
        *,
        expected: Any = None,
        observed: Any = None,
        reason: str | None = None,
    ) -> None:
        status = "unverified" if success is None else "passed" if success else "failed"
        self.checks.append(
            harness.check_result(
                check_id,
                status,
                expected=expected,
                observed=observed,
                reason=reason if status != "passed" else None,
            )
        )
        print(f"{status:10} {check_id}")

    def request(
        self,
        method: str,
        url: str,
        *,
        headers: dict[str, str] | None = None,
        body: dict[str, Any] | None = None,
        timeout_seconds: float = 10,
    ) -> tuple[int | None, Any, float, str | None]:
        return harness.request_json(
            method,
            url,
            headers=headers,
            body=body,
            timeout_seconds=timeout_seconds,
        )

    def sign_in(self, email: str, password: str) -> dict[str, str]:
        status, body, _, _ = self.request(
            "POST",
            CORE + "/api/v1/auth/login",
            body={"email": email, "password": password},
        )
        if status != 200 or not isinstance(body, dict) or not body.get("access_token"):
            raise RuntimeError("could not authenticate a test account")
        return {"Authorization": f"Bearer {body['access_token']}"}

    def prepare_users(self) -> None:
        admin_headers = self.sign_in(*ADMIN)
        for index in range(WORKERS):
            email = f"e2e-015-{self.run_id}-{index:03d}@metro.test"
            password = f"Aa1!{uuid.uuid4().hex}{uuid.uuid4().hex}"
            status, created, _, _ = self.request(
                "POST",
                CORE + "/api/v1/auth/register",
                body={"email": email, "password": password},
            )
            if status != 201 or not isinstance(created, dict):
                raise RuntimeError(f"could not register synthetic passenger {index}")
            headers = self.sign_in(email, password)
            order_id = str(uuid.uuid4())
            status, order, _, _ = self.request(
                "POST",
                CORE + "/api/v1/orders",
                headers={**headers, "Idempotency-Key": order_id},
                body={"ticket_type_id": "3-day-pass", "card_number": APPROVED_CARD},
                timeout_seconds=15,
            )
            if status not in {200, 201} or not isinstance(order, dict) or order.get("state") != "issued":
                raise RuntimeError(f"could not issue synthetic pass {index}")
            status, qr, _, _ = self.request(
                "GET",
                f"{CORE}/api/v1/tickets/{order['ticket_id']}/qr",
                headers=headers,
            )
            if status != 200 or not isinstance(qr, dict) or not qr.get("token"):
                raise RuntimeError(f"could not fetch synthetic pass token {index}")
            self.users.append({"headers": headers, "token": qr["token"]})

        self.register_buses(admin_headers)

    def register_buses(self, admin_headers: dict[str, str]) -> None:
        for index in range(BUS_COUNT):
            device_id = f"e2e-015-{self.run_id}-bus-{index:02d}"
            status, _, _, _ = self.request(
                "POST",
                CORE + "/api/v1/admin/devices",
                headers=admin_headers,
                body={
                    "id": device_id,
                    "name": f"Feature 015 synthetic bus {index:02d}",
                    "device_type": "bus",
                },
            )
            if status != 201:
                raise RuntimeError(f"could not register synthetic bus {index}")
            status, key_body, _, _ = self.request(
                "POST",
                f"{CORE}/api/v1/admin/devices/{device_id}/keys",
                headers=admin_headers,
            )
            if status != 201 or not isinstance(key_body, dict) or not key_body.get("key"):
                raise RuntimeError(f"could not issue key for synthetic bus {index}")
            self.buses.append(
                {
                    "id": device_id,
                    "key": key_body["key"],
                    "sequence": 0,
                    "sent_at": [],
                }
            )
        print(f"prepared {len(self.users)} synthetic passengers and {len(self.buses)} buses")

    def next_operation(self) -> str:
        with self.mix_lock:
            index = self.mix_index
            self.mix_index += 1
        return harness.operation_for_index(index)

    def perform(self, operation: str, user: dict[str, Any]) -> tuple[bool, float, str | None]:
        if operation == "read":
            date = datetime.now(timezone.utc).date().isoformat()
            status, body, elapsed, reason = self.request(
                "GET",
                f"{CORE}/api/v1/trips?line=S1&date={date}",
                timeout_seconds=10,
            )
            success = status == 200 and isinstance(body, dict) and isinstance(body.get("trips"), list)
        elif operation == "validation":
            status, body, elapsed, reason = self.request(
                "POST",
                CORE + "/api/v1/validations",
                headers={
                    "X-Device-Key": os.environ.get("015_VALIDATOR_KEY", "dev-validator-key-01"),
                    "Idempotency-Key": str(uuid.uuid4()),
                },
                body={"token": user["token"]},
                timeout_seconds=10,
            )
            success = (
                status == 200
                and isinstance(body, dict)
                and body.get("result") == "accepted"
            )
        else:
            status, body, elapsed, reason = self.request(
                "POST",
                CORE + "/api/v1/orders",
                headers={**user["headers"], "Idempotency-Key": str(uuid.uuid4())},
                body={"ticket_type_id": "single-ride", "card_number": APPROVED_CARD},
                timeout_seconds=15,
            )
            success = (
                status in {200, 201}
                and isinstance(body, dict)
                and body.get("state") == "issued"
            )
        detail = None if success else reason or f"HTTP status {status}"
        return success, elapsed, detail

    def passenger_worker(
        self,
        user: dict[str, Any],
        measurement_start: float,
        measurement_end: float,
    ) -> None:
        while time.monotonic() < measurement_end:
            operation = self.next_operation()
            started = time.monotonic()
            measured = measurement_start <= started < measurement_end
            success, elapsed, _ = self.perform(operation, user)
            if measured:
                with self.result_lock:
                    self.attempted[operation] += 1
                    self.total_attempted += 1
                    if success:
                        self.samples[operation].append(elapsed)
                    else:
                        self.failed[operation] += 1
                        self.total_failed += 1

    def send_bus_position(self, bus: dict[str, Any], measured: bool) -> bool:
        bus["sequence"] += 1
        recorded_at = datetime.now(timezone.utc).isoformat()
        sent_at = time.monotonic()
        status, _, _, _ = self.request(
            "POST",
            GATEWAY + "/api/v1/telemetry",
            headers={"X-Device-Key": bus["key"]},
            body={
                "kind": "position",
                "vehicle_id": bus["id"],
                "trip_id": None,
                "lat": 40.2,
                "lon": -8.4,
                "sequence": bus["sequence"],
                "recorded_at": recorded_at,
            },
            timeout_seconds=8,
        )
        success = status == 202
        if measured:
            if success:
                with self.bus_send_failure_lock:
                    bus["sent_at"].append(sent_at)
            else:
                with self.bus_send_failure_lock:
                    self.bus_send_failures += 1
        return success

    def bus_reporter(self, measurement_start: float, measurement_end: float) -> None:
        next_report = time.monotonic()
        with ThreadPoolExecutor(max_workers=BUS_COUNT) as executor:
            while next_report < measurement_end:
                now = time.monotonic()
                measured = measurement_start <= now < measurement_end
                futures = [
                    executor.submit(self.send_bus_position, bus, measured)
                    for bus in self.buses
                ]
                for future in futures:
                    future.result()
                next_report += BUS_INTERVAL_SECONDS
                wait = next_report - time.monotonic()
                if wait > 0:
                    time.sleep(wait)

    @staticmethod
    def parse_timestamp(value: str) -> datetime:
        return datetime.fromisoformat(value.replace("Z", "+00:00"))

    def position_monitor(self, measurement_start: float, measurement_end: float) -> None:
        expected = {bus["id"] for bus in self.buses}
        next_sample = measurement_start
        while time.monotonic() < measurement_end:
            now_mono = time.monotonic()
            if now_mono < next_sample:
                time.sleep(min(0.25, next_sample - now_mono))
                continue
            status, body, _, _ = self.request(
                "GET",
                CORE + "/api/v1/vehicles",
                timeout_seconds=5,
            )
            if now_mono >= measurement_start:
                if status != 200 or not isinstance(body, list):
                    self.position_missing = True
                else:
                    by_vehicle = {
                        item.get("vehicle_id"): item
                        for item in body
                        if isinstance(item, dict)
                    }
                    if not expected.issubset(by_vehicle):
                        self.position_missing = True
                    for vehicle_id in expected.intersection(by_vehicle):
                        stamp = by_vehicle[vehicle_id].get("recorded_at")
                        if not isinstance(stamp, str):
                            self.position_missing = True
                            continue
                        try:
                            age = (datetime.now(timezone.utc) - self.parse_timestamp(stamp)).total_seconds()
                        except ValueError:
                            self.position_invalid_samples += 1
                            continue
                        if age < 0:
                            self.position_invalid_samples += 1
                            continue
                        self.max_position_age = (
                            age if self.max_position_age is None else max(self.max_position_age, age)
                        )
            next_sample += 1.0

    def run_workload(self) -> None:
        began = time.monotonic()
        measurement_start = began + WARMUP_SECONDS
        measurement_end = measurement_start + MEASURE_SECONDS
        with ThreadPoolExecutor(max_workers=WORKERS + 2) as executor:
            futures = [
                executor.submit(
                    self.bus_reporter,
                    measurement_start,
                    measurement_end,
                ),
                executor.submit(
                    self.position_monitor,
                    measurement_start,
                    measurement_end,
                ),
            ]
            futures.extend(
                executor.submit(
                    self.passenger_worker,
                    user,
                    measurement_start,
                    measurement_end,
                )
                for user in self.users
            )
            for future in futures:
                future.result()

    def add_measurement_checks(self) -> None:
        actual_mix = dict(self.attempted)
        total = sum(actual_mix.values())
        mix_matches = all(
            abs(actual_mix[name] - total * proportion) <= 1
            for name, proportion in (
                ("read", 0.5),
                ("validation", 0.25),
                ("purchase", 0.25),
            )
        )
        self.add(
            "closed-loop-request-mix",
            mix_matches,
            expected={"proportions": {"read": 50, "validation": 25, "purchase": 25}},
            observed={"attempted": actual_mix, "total": total},
            reason="measured operation assignments deviated from the deterministic mix",
        )
        load_checks = harness.evaluate_load_results(
            self.samples,
            attempted_operations=self.total_attempted,
            failed_operations=self.total_failed,
            max_position_age_seconds=self.max_position_age,
            minimum_successful_samples=MINIMUM_SUCCESSFUL_SAMPLES,
            maximum_error_percent=MAXIMUM_ERROR_PERCENT,
            maximum_position_age_seconds=MAXIMUM_POSITION_AGE_SECONDS,
        )
        self.checks.extend(load_checks)
        for check in load_checks:
            print(f"{check['status']:10} {check['check_id']}")

        measured_bus_counts = {
            bus["id"]: len(bus["sent_at"]) for bus in self.buses
        }
        bus_gaps = {
            bus["id"]: max(
                (later - earlier for earlier, later in zip(bus["sent_at"], bus["sent_at"][1:])),
                default=0.0,
            )
            for bus in self.buses
        }
        bus_ok = (
            len(self.buses) == BUS_COUNT
            and all(count >= 50 for count in measured_bus_counts.values())
            and all(gap <= 10.0 for gap in bus_gaps.values())
            and self.bus_send_failures == 0
            and not self.position_missing
            and self.position_invalid_samples == 0
        )
        self.add(
            "bus-report-workload",
            bus_ok,
            expected={"buses": BUS_COUNT, "interval_seconds": BUS_INTERVAL_SECONDS},
            observed={
                "bus_count": len(self.buses),
                "successful_reports_per_bus_min": min(measured_bus_counts.values(), default=0),
                "maximum_inter_report_gap_seconds": max(bus_gaps.values(), default=None),
                "failed_reports": self.bus_send_failures,
                "position_missing": self.position_missing,
                "invalid_position_samples": self.position_invalid_samples,
            },
            reason="one or more synthetic buses did not maintain the required reporting workload",
        )

    def metrics_summary(self) -> dict[str, Any]:
        operations: dict[str, Any] = {}
        for operation, values in self.samples.items():
            operations[operation] = {
                "attempted": self.attempted[operation],
                "successful": len(values),
                "failed": self.failed[operation],
                "p50_ms": harness.percentile_ms(values, 50),
                "p95_ms": harness.percentile_ms(values, 95),
                "p99_ms": harness.percentile_ms(values, 99),
                "p95_limit_ms": harness.OPERATION_LIMITS_MS[operation],
            }
        error_percent = (
            self.total_failed * 100.0 / self.total_attempted
            if self.total_attempted
            else None
        )
        return {
            "workers": WORKERS,
            "operation_mix": {"read_percent": 50, "validation_percent": 25, "purchase_percent": 25},
            "operations": operations,
            "passenger_operations_attempted": self.total_attempted,
            "passenger_operations_failed": self.total_failed,
            "passenger_error_percent": error_percent,
            "bus_count": len(self.buses),
            "bus_interval_seconds": BUS_INTERVAL_SECONDS,
            "bus_reports_failed": self.bus_send_failures,
            "maximum_position_age_seconds": self.max_position_age,
        }

    def run(self) -> int:
        try:
            if not local_http_target(CORE) or not local_http_target(GATEWAY):
                raise RuntimeError("015 load runner only targets loopback HTTP services")
            harness.verify_local_docker_context()
            self.project = harness.verify_isolated_compose_project(
                (
                    "core-api",
                    "notifications",
                    "passenger-web",
                    "telemetry-gateway",
                    "bus-simulator",
                    "payment-mock",
                    "postgres",
                    "nats",
                )
            )
            harness.verify_loopback_service_ports(
                {
                    "core-api": target_port(CORE, int(os.environ.get("CORE_PORT", "8080"))),
                    "telemetry-gateway": int(os.environ.get("GATEWAY_PORT", "8083")),
                    "nats": int(os.environ.get("NATS_PORT", "4222")),
                }
            )
            self.prepare_users()
            self.add(
                "isolated-compose-project",
                True,
                expected="unique metro-015 project with loopback service ports",
                observed=self.project,
            )
            self.run_workload()
            self.add_measurement_checks()
        except (RuntimeError, ValueError, OSError, KeyError) as error:
            self.add(
                "load-precondition",
                None,
                expected="isolated Compose stack and fully provisioned synthetic workload",
                observed=type(error).__name__,
                reason=str(error),
            )
        report = harness.build_report(
            suite="load",
            revision=self.revision,
            environment=self.environment,
            started_at=self.started_at,
            finished_at=harness.utc_now_iso(),
            configuration={
                "compose_project": self.project.get("project"),
                "workers": WORKERS,
                "worker_model": "closed-loop; one in-flight request per worker; no think-time",
                "operation_cycle": ["read", "read", "validation", "purchase"],
                "buses": BUS_COUNT,
                "bus_interval_seconds": BUS_INTERVAL_SECONDS,
                "warmup_seconds": WARMUP_SECONDS,
                "measurement_seconds": MEASURE_SECONDS,
                "minimum_successful_samples_per_operation": MINIMUM_SUCCESSFUL_SAMPLES,
                "maximum_error_percent": MAXIMUM_ERROR_PERCENT,
                "maximum_position_age_seconds": MAXIMUM_POSITION_AGE_SECONDS,
            },
            checks=self.checks,
            summary=self.metrics_summary(),
            run_id=self.run_id,
        )
        report_path = harness.write_report(report, self.report_path)
        print(f"report: {report_path}")
        return harness.exit_code(report["status"])


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--revision", default=os.environ.get("IMAGE_TAG", "unknown"))
    parser.add_argument("--environment", choices=("local-compose", "development"), default="local-compose")
    parser.add_argument("--report", default="artifacts/015-load.json")
    arguments = parser.parse_args()
    return LoadRunner(arguments.revision, arguments.environment, arguments.report).run()


if __name__ == "__main__":
    raise SystemExit(main())
