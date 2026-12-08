"""NFR-10 outage isolation and NFR-13 restart/event recovery for feature 015."""

from __future__ import annotations

import argparse
import json
import os
import socket
import time
import uuid
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable
from urllib.parse import urlparse

import failure_load_common as harness

REQUIRED_SERVICES = (
    "core-api",
    "notifications",
    "passenger-web",
    "telemetry-gateway",
    "bus-simulator",
    "payment-mock",
    "postgres",
    "nats",
)
CORE = os.environ.get("CORE_URL", f"http://127.0.0.1:{os.environ.get('CORE_PORT', '8080')}")
WEB = f"http://127.0.0.1:{os.environ.get('WEB_PORT', '8082')}"
GATEWAY = f"http://127.0.0.1:{os.environ.get('GATEWAY_PORT', '8083')}"
SIMULATOR = f"http://127.0.0.1:{os.environ.get('SIMULATOR_PORT', '8084')}"
PAYMENT = f"http://127.0.0.1:{os.environ.get('PAYMENT_PORT', '8085')}"
APPROVED_CARD = "4242424242424242"
PASSENGER_CREDENTIALS = ("operator@metro.test", "dev-operator-pass")
VALIDATOR_KEY = os.environ.get("015_VALIDATOR_KEY", "dev-validator-key-01")
BUS_KEY = os.environ.get("015_BUS_KEY", "dev-key-01")
SERVICE_TOKEN = os.environ.get("AUTH_SERVICE_TOKEN", "dev-only-service-token")


def json_request(
    method: str,
    url: str,
    *,
    body: dict[str, Any] | None = None,
    headers: dict[str, str] | None = None,
    timeout_seconds: float = 10.0,
) -> tuple[int | None, Any, float, str | None]:
    return harness.request_json(
        method,
        url,
        body=body,
        headers=headers,
        timeout_seconds=timeout_seconds,
    )


def local_http_target(url: str) -> bool:
    parsed = urlparse(url)
    return parsed.scheme == "http" and parsed.hostname in {"localhost", "127.0.0.1"}


def target_port(url: str, default: int) -> int:
    return urlparse(url).port or default


class FailureRunner:
    def __init__(self, revision: str, environment: str, report_path: str) -> None:
        self.revision = revision
        self.environment = environment
        self.report_path = report_path
        self.run_id = str(uuid.uuid4())
        self.started_at = harness.utc_now_iso()
        self.checks: list[dict[str, Any]] = []
        self.passenger_headers: dict[str, str] = {}
        self.operator_headers: dict[str, str] = {}
        self.account_id = ""
        self.base_ticket_token = ""
        self.stopped_services: set[str] = set()
        self.project: dict[str, Any] = {}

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
        result = harness.check_result(
            check_id,
            status,
            expected=expected,
            observed=observed,
            reason=reason if status != "passed" else None,
        )
        self.checks.append(result)
        print(f"{status:10} {check_id}")

    def psql(self, database: str, sql: str) -> str:
        output = harness.compose(
            "exec",
            "-T",
            "postgres",
            "psql",
            "-U",
            "metro",
            "-d",
            database,
            "-At",
            "-v",
            "ON_ERROR_STOP=1",
            "-c",
            sql,
        )
        return output.strip()

    def sign_in(self, email: str, password: str) -> dict[str, str]:
        status, body, _, _ = json_request(
            "POST",
            CORE + "/api/v1/auth/login",
            body={"email": email, "password": password},
        )
        if status != 200 or not isinstance(body, dict) or not body.get("access_token"):
            raise RuntimeError("could not authenticate a seeded test account")
        return {"Authorization": f"Bearer {body['access_token']}"}

    def prepare_account(self) -> None:
        self.operator_headers = self.sign_in(*PASSENGER_CREDENTIALS)
        email = f"e2e-015-{self.run_id.replace('-', '')}@metro.test"
        password = f"Aa1!{uuid.uuid4().hex}{uuid.uuid4().hex}"
        status, body, _, _ = json_request(
            "POST",
            CORE + "/api/v1/auth/register",
            body={"email": email, "password": password},
        )
        if status != 201 or not isinstance(body, dict) or not body.get("id"):
            raise RuntimeError("could not register the synthetic passenger")
        self.account_id = body["id"]
        self.passenger_headers = self.sign_in(email, password)

    def purchase_ticket(self, ticket_type: str = "single-ride") -> tuple[str, str]:
        order_id = str(uuid.uuid4())
        headers = {
            **self.passenger_headers,
            "Idempotency-Key": order_id,
        }
        status, body, _, _ = json_request(
            "POST",
            CORE + "/api/v1/orders",
            headers=headers,
            body={"ticket_type_id": ticket_type, "card_number": APPROVED_CARD},
            timeout_seconds=15,
        )
        if status not in {200, 201} or not isinstance(body, dict) or body.get("state") != "issued":
            raise RuntimeError("could not issue a synthetic test ticket")
        ticket_id = body.get("ticket_id")
        status, qr, _, _ = json_request(
            "GET",
            f"{CORE}/api/v1/tickets/{ticket_id}/qr",
            headers=self.passenger_headers,
        )
        if status != 200 or not isinstance(qr, dict) or not qr.get("token"):
            raise RuntimeError("could not fetch a synthetic ticket token")
        return order_id, qr["token"]

    def subscribe(self) -> None:
        status, _, _, _ = json_request(
            "POST",
            WEB + "/api/v1/subscriptions",
            headers=self.passenger_headers,
            body={"target_kind": "line", "target_id": "U1"},
        )
        if status not in {200, 201}:
            raise RuntimeError("synthetic passenger could not subscribe to the test line")

    def schedule_read(self, base: str = CORE) -> bool:
        date = datetime.now(timezone.utc).date().isoformat()
        status, body, _, _ = json_request(
            "GET",
            f"{base}/api/v1/trips?line=S1&date={date}",
        )
        return status == 200 and isinstance(body, dict) and isinstance(body.get("trips"), list)

    def validate_ticket(self, token: str) -> tuple[bool, int | None]:
        status, body, _, _ = json_request(
            "POST",
            CORE + "/api/v1/validations",
            headers={
                "X-Device-Key": VALIDATOR_KEY,
                "Idempotency-Key": str(uuid.uuid4()),
            },
            body={"token": token},
        )
        return (
            status == 200
            and isinstance(body, dict)
            and body.get("result") == "accepted",
            status,
        )

    def create_disruption_event(self) -> dict[str, Any]:
        now = datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")
        request_id = str(uuid.uuid4())
        status, body, _, _ = json_request(
            "POST",
            CORE + "/api/v1/admin/disruptions",
            headers={**self.operator_headers, "Idempotency-Key": request_id},
            body={
                "kind": "other",
                "scopes": [{"kind": "line", "id": "U1"}],
                "description": "Synthetic feature 015 recovery check.",
                "starts_at": now,
            },
            timeout_seconds=20,
        )
        if status not in {200, 201} or not isinstance(body, dict) or not body.get("id"):
            raise RuntimeError("could not create the synthetic disruption event")
        disruption_id = body["id"]
        query = (
            "SELECT payload::text FROM outbox "
            "WHERE subject = 'core.v1.disruption.changed' "
            f"AND payload->'data'->>'disruption_id' = '{disruption_id}' "
            "ORDER BY created_at LIMIT 1"
        )
        deadline = time.monotonic() + 30
        event: dict[str, Any] | None = None
        while time.monotonic() < deadline:
            raw = self.psql("core", query)
            if raw:
                event = json.loads(raw)
                break
            time.sleep(0.25)
        if event is None or not event.get("event_id"):
            raise RuntimeError("the synthetic event did not appear in the core outbox")
        return event

    def event_effect_counts(self, event_id: str) -> tuple[int, int]:
        processed = int(
            self.psql(
                "notifications",
                f"SELECT count(*) FROM processed_events WHERE event_id = '{event_id}'",
            )
        )
        inbox = int(
            self.psql(
                "notifications",
                "SELECT count(*) FROM notifications "
                f"WHERE event_id = '{event_id}' AND account_id = '{self.account_id}'",
            )
        )
        return processed, inbox

    def wait_for_event_effect(
        self, event_id: str, seconds: float = 60
    ) -> tuple[tuple[int, int], str | None]:
        deadline = time.monotonic() + seconds
        last_counts = (0, 0)
        last_query_failed = False
        while time.monotonic() < deadline:
            try:
                last_counts = self.event_effect_counts(event_id)
                last_query_failed = False
                processed, inbox = last_counts
                if processed == 1 and inbox == 1:
                    return last_counts, None
            except (RuntimeError, ValueError):
                last_query_failed = True
            time.sleep(0.5)
        reason = "could not query notifications persistence" if last_query_failed else None
        return last_counts, reason

    def outbox_published(self, event_id: str) -> bool:
        value = self.psql(
            "core",
            "SELECT count(*) FROM outbox "
            f"WHERE payload->>'event_id' = '{event_id}' AND published_at IS NOT NULL",
        )
        return value == "1"

    def send_duplicate_event(self, event: dict[str, Any]) -> None:
        host = os.environ.get("NATS_HOST", "127.0.0.1")
        port = int(os.environ.get("NATS_PORT", "4222"))
        with socket.create_connection((host, port), timeout=5) as connection:
            connection.settimeout(5)
            greeting = connection.recv(4096)
            if b"INFO " not in greeting or b"-ERR" in greeting:
                raise RuntimeError("NATS did not provide its client greeting")
            connection.sendall(
                b'CONNECT {"verbose":false,"pedantic":false,"name":"015-runner",'
                b'"lang":"python","version":"3","protocol":1}\r\nPING\r\n'
            )
            reply = connection.recv(4096)
            if b"PONG" not in reply:
                raise RuntimeError("NATS did not acknowledge the client connection")
            headers = (
                "NATS/1.0\r\nNats-Msg-Id: 015-duplicate-"
                + uuid.uuid4().hex
                + "\r\n\r\n"
            ).encode()
            payload = json.dumps(event, separators=(",", ":")).encode()
            command = (
                f"HPUB core.v1.disruption.changed {len(headers)} "
                f"{len(headers) + len(payload)}\r\n"
            ).encode()
            connection.sendall(command + headers + payload + b"\r\nPING\r\n")
            if b"PONG" not in connection.recv(4096):
                raise RuntimeError("NATS did not acknowledge the duplicate publication")

    def verify_event(self, check_id: str, event: dict[str, Any]) -> bool:
        event_id = event["event_id"]
        (processed, inbox), blocked_reason = self.wait_for_event_effect(event_id)
        if blocked_reason:
            self.add(
                check_id,
                None,
                expected={"processed_markers": 1, "notification_effects": 1},
                observed={
                    "event_id": event_id,
                    "processed_markers": processed,
                    "notification_effects": inbox,
                },
                reason=blocked_reason,
            )
            return False
        if processed != 1 or inbox != 1:
            duplicate_count = max(processed - 1, 0) + max(inbox - 1, 0)
            self.add(
                check_id,
                False,
                expected={"processed_markers": 1, "notification_effects": 1},
                observed={
                    "event_id": event_id,
                    "processed_markers": processed,
                    "notification_effects": inbox,
                    "duplicate_effects": duplicate_count,
                },
                reason="event produced a missing or duplicate durable notification effect",
            )
            return False
        try:
            published = self.outbox_published(event_id)
        except (RuntimeError, ValueError):
            published = False
        if not published:
            self.add(
                check_id,
                None,
                expected={"outbox_published": True},
                observed={"event_id": event_id},
                reason="could not verify the outbox publication state",
            )
            return False
        self.add(
            check_id,
            True,
            expected={"processed_markers": 1, "notification_effects": 1},
            observed={
                "event_id": event_id,
                "processed_markers": 1,
                "notification_effects": 1,
                "published": published,
            },
        )
        return True

    def outage_case(
        self,
        check_id: str,
        services: tuple[str, ...],
        *,
        payment_case: bool = False,
        telemetry_case: bool = False,
    ) -> None:
        _, token = self.purchase_ticket()
        order_id = str(uuid.uuid4()) if payment_case else None
        self.stop_services(services)
        try:
            schedule_ok = self.schedule_read()
            validation_ok, validation_status = self.validate_ticket(token)
            self.add(
                f"{check_id}-journeys",
                schedule_ok and validation_ok,
                expected={"schedule_read": "200", "issued_ticket_validation": "accepted"},
                observed={
                    "schedule_read": schedule_ok,
                    "validation_status": validation_status,
                    "validation_accepted": validation_ok,
                },
                reason="schedule read or issued-ticket validation failed during outage",
            )
            if payment_case and order_id:
                status, body, _, _ = json_request(
                    "POST",
                    CORE + "/api/v1/orders",
                    headers={**self.passenger_headers, "Idempotency-Key": order_id},
                    body={"ticket_type_id": "single-ride", "card_number": APPROVED_CARD},
                    timeout_seconds=10,
                )
                pending = status == 202 and isinstance(body, dict) and body.get("state") == "pending"
                self.add(
                    f"{check_id}-purchase-pending",
                    pending,
                    expected={"status": 202, "state": "pending"},
                    observed={"status": status, "state": body.get("state") if isinstance(body, dict) else None},
                    reason="purchase did not remain pending with payment-mock unavailable",
                )
        finally:
            self.start_services(services)
        recovery_seconds = self.wait_service_recovery(
            check_id, payment_case, order_id, telemetry_case
        )
        self.add(
            f"{check_id}-recovery",
            recovery_seconds is not None and recovery_seconds <= 60,
            expected="relevant service operation recovers after restoration",
            observed={"seconds": recovery_seconds},
            reason="relevant operation did not recover within 60 seconds",
        )
        if not telemetry_case and not payment_case and "notifications" in services:
            event = self.create_disruption_event()
            self.verify_event(f"{check_id}-event-recovery", event)

    def stop_services(self, services: tuple[str, ...]) -> None:
        harness.compose("stop", "--timeout", "0", *services)
        self.stopped_services.update(services)

    def start_services(self, services: tuple[str, ...]) -> None:
        harness.compose("start", *services)
        self.stopped_services.difference_update(services)

    def wait_until(self, predicate: Callable[[], bool], seconds: float = 60) -> bool:
        return self.wait_duration(predicate, seconds) is not None

    def wait_duration(
        self, predicate: Callable[[], bool], seconds: float = 60
    ) -> float | None:
        started = time.monotonic()
        deadline = started + seconds
        while time.monotonic() < deadline:
            try:
                if predicate():
                    return time.monotonic() - started
            except (RuntimeError, ValueError, OSError):
                pass
            time.sleep(0.5)
        return None

    def wait_service_recovery(
        self,
        check_id: str,
        payment_case: bool,
        order_id: str | None,
        telemetry_case: bool,
    ) -> float | None:
        started = time.monotonic()
        if payment_case and order_id:
            result: dict[str, Any] = {}

            def retry_purchase() -> bool:
                status, body, _, _ = json_request(
                    "POST",
                    CORE + "/api/v1/orders",
                    headers={**self.passenger_headers, "Idempotency-Key": order_id},
                    body={"ticket_type_id": "single-ride", "card_number": APPROVED_CARD},
                    timeout_seconds=15,
                )
                if status in {200, 201} and isinstance(body, dict) and body.get("state") == "issued":
                    result["ticket_id"] = body.get("ticket_id")
                    return True
                return False

            if not self.wait_until(retry_purchase):
                return None
            tickets_status, tickets, _, _ = json_request(
                "GET",
                CORE + "/api/v1/tickets?limit=100",
                headers=self.passenger_headers,
            )
            if tickets_status != 200 or not isinstance(tickets, list):
                return None
            order_tickets = [ticket for ticket in tickets if ticket.get("order_id") == order_id]
            if len(order_tickets) != 1:
                return None
            return time.monotonic() - started
        if telemetry_case:
            return self.wait_duration(self.send_telemetry)
        if "notifications" in check_id:
            return self.wait_duration(
                lambda: json_request(
                    "GET", WEB + "/api/v1/notifications?limit=1", headers=self.passenger_headers
                )[0] == 200
            )
        return self.wait_duration(self.schedule_read)

    def send_telemetry(self) -> bool:
        status, _, _, _ = json_request(
            "POST",
            GATEWAY + "/api/v1/telemetry",
            headers={"X-Device-Key": BUS_KEY},
            body={
                "kind": "position",
                "vehicle_id": "bus-01",
                "trip_id": None,
                "lat": 40.2,
                "lon": -8.4,
                "sequence": int(time.time() * 1000),
                "recorded_at": datetime.now(timezone.utc).isoformat(),
            },
        )
        return status == 202

    def restart_matrix(self) -> None:
        for service in REQUIRED_SERVICES:
            restart_started = time.monotonic()
            if service in {"notifications", "nats"}:
                event: dict[str, Any] | None = None
                self.stop_services((service,))
                try:
                    event = self.create_disruption_event()
                finally:
                    self.start_services((service,))
            else:
                event = self.create_disruption_event()
                self.stop_services((service,))
                self.start_services((service,))
            restart_command_seconds = time.monotonic() - restart_started
            recovery_seconds = self.wait_duration(
                lambda: self.service_functional_check(service)
            )
            self.add(
                f"restart-{service}",
                recovery_seconds is not None and recovery_seconds <= 60,
                expected={"functional_recovery_seconds": 60},
                observed={
                    "restart_command_seconds": restart_command_seconds,
                    "functional_recovery_seconds": recovery_seconds,
                },
                reason="functional check did not recover within 60 seconds",
            )
            if event is not None:
                self.verify_event(f"restart-{service}-event-effect", event)
        try:
            event = self.create_disruption_event()
            baseline_ready = self.verify_event("duplicate-event-baseline", event)
            if baseline_ready:
                self.send_duplicate_event(event)
                time.sleep(2)
                processed, inbox = self.event_effect_counts(event["event_id"])
                self.add(
                    "duplicate-event-idempotency",
                    processed == 1 and inbox == 1,
                    expected={"processed_markers": 1, "notification_effects": 1},
                    observed={"processed_markers": processed, "notification_effects": inbox},
                    reason="redelivered event produced a missing or duplicate durable effect",
                )
            else:
                self.add(
                    "duplicate-event-idempotency",
                    None,
                    expected="same event delivered twice",
                    observed="baseline event effect unavailable",
                    reason="could not establish a baseline event before duplicate delivery",
                )
        except (RuntimeError, OSError, ValueError) as error:
            self.add(
                "duplicate-event-idempotency",
                None,
                expected="same event delivered twice",
                observed=type(error).__name__,
                reason="could not exercise duplicate delivery",
            )

    def service_functional_check(self, service: str) -> bool:
        if service in {"core-api", "postgres"}:
            return self.schedule_read()
        if service == "passenger-web":
            return self.schedule_read(WEB)
        if service == "notifications":
            return json_request(
                "GET",
                WEB + "/api/v1/notifications?limit=1",
                headers=self.passenger_headers,
            )[0] == 200
        if service == "telemetry-gateway":
            return self.send_telemetry()
        if service == "bus-simulator":
            status, body, _, _ = json_request(
                "GET",
                SIMULATOR + "/api/v1/vehicles",
                headers={"X-Service-Token": SERVICE_TOKEN},
            )
            return status == 200 and isinstance(body, list) and bool(body)
        if service == "payment-mock":
            return json_request("GET", PAYMENT + f"/api/v1/charges/{uuid.uuid4()}")[0] == 404
        if service == "nats":
            return self.send_telemetry()
        return False

    def run(self) -> int:
        try:
            if not all(local_http_target(url) for url in (CORE, WEB, GATEWAY, SIMULATOR, PAYMENT)):
                raise RuntimeError("015 fault and load runners only target loopback HTTP services")
            harness.verify_local_docker_context()
            self.project = harness.verify_isolated_compose_project(REQUIRED_SERVICES)
            harness.verify_loopback_service_ports(
                {
                    "core-api": target_port(CORE, int(os.environ.get("CORE_PORT", "8080"))),
                    "passenger-web": int(os.environ.get("WEB_PORT", "8082")),
                    "telemetry-gateway": int(os.environ.get("GATEWAY_PORT", "8083")),
                    "bus-simulator": int(os.environ.get("SIMULATOR_PORT", "8084")),
                    "payment-mock": int(os.environ.get("PAYMENT_PORT", "8085")),
                    "nats": int(os.environ.get("NATS_PORT", "4222")),
                }
            )
            self.prepare_account()
            self.subscribe()
            self.add(
                "isolated-compose-project",
                True,
                expected="unique metro-015 project with local, non-external volumes",
                observed=self.project,
            )
            self.outage_case("outage-notifications", ("notifications",))
            self.outage_case(
                "outage-telemetry",
                ("telemetry-gateway", "bus-simulator"),
                telemetry_case=True,
            )
            self.outage_case("outage-payment", ("payment-mock",), payment_case=True)
            self.restart_matrix()
        except (RuntimeError, ValueError, OSError, KeyError) as error:
            self.add(
                "runner-precondition",
                None,
                expected="isolated Compose stack and required test APIs",
                observed=type(error).__name__,
                reason=str(error),
            )
        finally:
            if self.stopped_services:
                try:
                    self.start_services(tuple(sorted(self.stopped_services)))
                except RuntimeError as error:
                    self.add(
                        "restore-stopped-services",
                        None,
                        expected="all stopped services returned to running state",
                        observed=type(error).__name__,
                        reason="cleanup could not start every stopped service",
                    )
        report = harness.build_report(
            suite="failure-recovery",
            revision=self.revision,
            environment=self.environment,
            started_at=self.started_at,
            finished_at=harness.utc_now_iso(),
            configuration={
                "compose_project": self.project.get("project"),
                "outage_cases": [
                    ["notifications"],
                    ["telemetry-gateway", "bus-simulator"],
                    ["payment-mock"],
                ],
                "restart_services": list(REQUIRED_SERVICES),
                "functional_recovery_limit_seconds": 60,
                "event_evidence": "core outbox -> notifications processed_events and inbox",
            },
            checks=self.checks,
            summary={
                "passed": sum(c["status"] == "passed" for c in self.checks),
                "failed": sum(c["status"] == "failed" for c in self.checks),
                "unverified": sum(c["status"] == "unverified" for c in self.checks),
            },
            run_id=self.run_id,
        )
        report_path = harness.write_report(report, self.report_path)
        print(f"report: {report_path}")
        return harness.exit_code(report["status"])


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--revision", default=os.environ.get("IMAGE_TAG", "unknown"))
    parser.add_argument("--environment", choices=("local-compose", "development"), default="local-compose")
    parser.add_argument("--report", default="artifacts/015-failure-recovery.json")
    arguments = parser.parse_args()
    return FailureRunner(arguments.revision, arguments.environment, arguments.report).run()


if __name__ == "__main__":
    raise SystemExit(main())
