"""Shared result/report helpers for feature 015 runners."""

from __future__ import annotations

import json
import math
import os
import re
import subprocess
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any
import urllib.error
import urllib.request
import uuid

SCHEMA_VERSION = 1
OPERATION_LIMITS_MS = {
    "read": 500.0,
    "validation": 1000.0,
    "purchase": 3000.0,
}
MINIMUM_SUCCESSFUL_SAMPLES = 1000
MAXIMUM_ERROR_PERCENT = 1.0
MAXIMUM_POSITION_AGE_SECONDS = 10.0
OPERATION_CYCLE = ("read", "read", "validation", "purchase")
SENSITIVE_FIELD_PARTS = (
    "authorization",
    "access_token",
    "password",
    "secret",
    "credential",
    "device_key",
    "card_number",
    "qr_token",
    "bearer",
)


def check_result(
    check_id: str,
    status: str,
    *,
    expected: Any = None,
    observed: Any = None,
    reason: str | None = None,
) -> dict[str, Any]:
    if status not in {"passed", "failed", "unverified"}:
        raise ValueError(f"invalid check status: {status}")
    if status == "passed" and reason is not None:
        raise ValueError("passing checks cannot include a failure reason")
    if status != "passed" and not reason:
        raise ValueError("failed and unverified checks require a reason")
    return {
        "check_id": check_id,
        "status": status,
        "expected": expected,
        "observed": observed,
        "reason": reason,
    }


def report_status(checks: list[dict[str, Any]]) -> str:
    statuses = {check.get("status") for check in checks}
    if statuses - {"passed", "failed", "unverified"}:
        raise ValueError("checks contain an invalid status")
    if "failed" in statuses:
        return "failed"
    if "unverified" in statuses:
        return "unverified"
    if statuses == {"passed"}:
        return "passed"
    return "unverified"


def exit_code(status: str) -> int:
    try:
        return {"passed": 0, "failed": 1, "unverified": 2}[status]
    except KeyError as error:
        raise ValueError(f"invalid report status: {status}") from error


def operation_for_index(index: int) -> str:
    if index < 0:
        raise ValueError("operation index must be non-negative")
    return OPERATION_CYCLE[index % len(OPERATION_CYCLE)]


def operation_mix_counts(total: int) -> dict[str, int]:
    if total < 0:
        raise ValueError("operation count must be non-negative")
    cycles, remainder = divmod(total, len(OPERATION_CYCLE))
    return {
        operation: OPERATION_CYCLE.count(operation) * cycles
        + OPERATION_CYCLE[:remainder].count(operation)
        for operation in ("read", "validation", "purchase")
    }


def recovery_result(
    check_id: str,
    elapsed_seconds: float | None,
    *,
    maximum_seconds: float = 60.0,
    blocked_reason: str | None = None,
) -> dict[str, Any]:
    if blocked_reason:
        return check_result(
            check_id,
            "unverified",
            expected={"maximum_seconds": maximum_seconds},
            observed={"seconds": elapsed_seconds},
            reason=blocked_reason,
        )
    if elapsed_seconds is None:
        return check_result(
            check_id,
            "unverified",
            expected={"maximum_seconds": maximum_seconds},
            observed=None,
            reason="recovery could not be measured",
        )
    passed = elapsed_seconds <= maximum_seconds
    return check_result(
        check_id,
        "passed" if passed else "failed",
        expected={"maximum_seconds": maximum_seconds},
        observed={"seconds": elapsed_seconds},
        reason=None if passed else "functional recovery exceeded its time limit",
    )


def durable_effect_result(
    check_id: str,
    *,
    expected_count: int,
    observed_count: int | None,
    duplicate_count: int = 0,
    blocked_reason: str | None = None,
) -> dict[str, Any]:
    expected = {"effect_count": expected_count, "duplicate_count": 0}
    observed = {"effect_count": observed_count, "duplicate_count": duplicate_count}
    if blocked_reason:
        return check_result(
            check_id,
            "unverified",
            expected=expected,
            observed=observed,
            reason=blocked_reason,
        )
    if observed_count is None:
        return check_result(
            check_id,
            "unverified",
            expected=expected,
            observed=observed,
            reason="durable effect count could not be read",
        )
    passed = observed_count == expected_count and duplicate_count == 0
    return check_result(
        check_id,
        "passed" if passed else "failed",
        expected=expected,
        observed=observed,
        reason=None if passed else "durable effects were missing or duplicated",
    )


def redact(value: Any) -> Any:
    if isinstance(value, dict):
        redacted = {}
        for key, item in value.items():
            normalized = str(key).lower().replace("-", "_")
            if any(part in normalized for part in SENSITIVE_FIELD_PARTS):
                redacted[key] = "[REDACTED]"
            else:
                redacted[key] = redact(item)
        return redacted
    if isinstance(value, list):
        return [redact(item) for item in value]
    if isinstance(value, tuple):
        return [redact(item) for item in value]
    return value


def build_report(
    *,
    suite: str,
    revision: str,
    environment: str,
    started_at: str,
    finished_at: str,
    configuration: dict[str, Any],
    checks: list[dict[str, Any]],
    summary: dict[str, Any],
    run_id: str | None = None,
) -> dict[str, Any]:
    if suite not in {"failure-recovery", "load"}:
        raise ValueError(f"invalid suite: {suite}")
    if environment not in {"local-compose", "development"}:
        raise ValueError(f"invalid environment: {environment}")
    report_checks = list(checks)
    if not revision or revision == "unknown":
        report_checks.append(
            check_result(
                "tested-revision",
                "unverified",
                expected="explicit tested revision",
                observed=revision or "unknown",
                reason="tested revision was not supplied",
            )
        )
    report = {
        "schema_version": SCHEMA_VERSION,
        "run_id": run_id or str(uuid.uuid4()),
        "suite": suite,
        "revision": revision or "unknown",
        "environment": environment,
        "started_at": started_at,
        "finished_at": finished_at,
        "configuration": configuration,
        "status": report_status(report_checks),
        "checks": report_checks,
        "summary": summary,
    }
    return redact(report)


def write_report(report: dict[str, Any], path: str | Path) -> Path:
    destination = Path(path)
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(
        json.dumps(report, indent=2, sort_keys=True, ensure_ascii=True) + "\n",
        encoding="utf-8",
    )
    return destination


def percentile_ms(samples: list[float], percentile: int) -> float | None:
    if not 1 <= percentile <= 100:
        raise ValueError("percentile must be between 1 and 100")
    if not samples:
        return None
    if any(not math.isfinite(sample) or sample < 0 for sample in samples):
        raise ValueError("latency samples must be finite and non-negative")
    ordered = sorted(samples)
    rank = math.ceil(percentile * len(ordered) / 100)
    return ordered[rank - 1]


def evaluate_load_results(
    samples: dict[str, list[float]],
    *,
    attempted_operations: int,
    failed_operations: int,
    max_position_age_seconds: float | None,
    minimum_successful_samples: int = MINIMUM_SUCCESSFUL_SAMPLES,
    maximum_error_percent: float = MAXIMUM_ERROR_PERCENT,
    maximum_position_age_seconds: float = MAXIMUM_POSITION_AGE_SECONDS,
) -> list[dict[str, Any]]:
    checks = []
    for operation, limit_ms in OPERATION_LIMITS_MS.items():
        operation_samples = samples.get(operation, [])
        p95 = percentile_ms(operation_samples, 95)
        observed = {
            "successful_samples": len(operation_samples),
            "p95_ms": p95,
        }
        expected = {
            "minimum_successful_samples": minimum_successful_samples,
            "maximum_p95_ms": limit_ms,
        }
        if len(operation_samples) < minimum_successful_samples:
            checks.append(
                check_result(
                    f"{operation}-p95",
                    "unverified",
                    expected=expected,
                    observed=observed,
                    reason="insufficient successful samples",
                )
            )
        elif p95 is not None and p95 <= limit_ms:
            checks.append(
                check_result(
                    f"{operation}-p95",
                    "passed",
                    expected=expected,
                    observed=observed,
                )
            )
        else:
            checks.append(
                check_result(
                    f"{operation}-p95",
                    "failed",
                    expected=expected,
                    observed=observed,
                    reason="p95 latency exceeded its limit",
                )
            )

    error_percent = (
        failed_operations * 100.0 / attempted_operations
        if attempted_operations > 0
        else None
    )
    if error_percent is None:
        checks.append(
            check_result(
                "passenger-error-rate",
                "unverified",
                expected={"maximum_percent": maximum_error_percent},
                observed={"attempted": attempted_operations, "failed": failed_operations},
                reason="no measured passenger operations",
            )
        )
    else:
        checks.append(
            check_result(
                "passenger-error-rate",
                "passed" if error_percent <= maximum_error_percent else "failed",
                expected={"maximum_percent": maximum_error_percent},
                observed={
                    "attempted": attempted_operations,
                    "failed": failed_operations,
                    "percent": error_percent,
                },
                reason=(
                    None
                    if error_percent <= maximum_error_percent
                    else "passenger operation error rate exceeded its limit"
                ),
            )
        )

    if max_position_age_seconds is None or not math.isfinite(max_position_age_seconds):
        checks.append(
            check_result(
                "position-age",
                "unverified",
                expected={"maximum_seconds": maximum_position_age_seconds},
                observed={"maximum_seconds": max_position_age_seconds},
                reason="no valid bus-position age samples",
            )
        )
    else:
        within_limit = max_position_age_seconds <= maximum_position_age_seconds
        checks.append(
            check_result(
                "position-age",
                "passed" if within_limit else "failed",
                expected={"maximum_seconds": maximum_position_age_seconds},
                observed={"maximum_seconds": max_position_age_seconds},
                reason=None if within_limit else "bus-position age exceeded its limit",
            )
        )
    return checks


def utc_now_iso() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace(
        "+00:00", "Z"
    )


def request_json(
    method: str,
    url: str,
    *,
    body: dict[str, Any] | None = None,
    headers: dict[str, str] | None = None,
    timeout_seconds: float = 10.0,
) -> tuple[int | None, Any, float, str | None]:
    encoded = json.dumps(body).encode("utf-8") if body is not None else None
    request = urllib.request.Request(
        url,
        data=encoded,
        method=method,
        headers=headers or {},
    )
    if encoded is not None:
        request.add_header("Content-Type", "application/json")
    started = time.monotonic()
    try:
        with urllib.request.urlopen(request, timeout=timeout_seconds) as response:
            status, raw = response.status, response.read()
        reason = None
    except urllib.error.HTTPError as error:
        status, raw = error.code, error.read()
        reason = None
    except (OSError, TimeoutError) as error:
        return None, None, (time.monotonic() - started) * 1000, type(error).__name__
    elapsed_ms = (time.monotonic() - started) * 1000
    if not raw:
        return status, None, elapsed_ms, reason
    try:
        return status, json.loads(raw), elapsed_ms, reason
    except (UnicodeDecodeError, json.JSONDecodeError):
        return status, None, elapsed_ms, "response was not valid JSON"


def compose(*arguments: str, timeout_seconds: int = 90) -> str:
    try:
        result = subprocess.run(
            ["docker", "compose", *arguments],
            check=False,
            capture_output=True,
            text=True,
            timeout=timeout_seconds,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise RuntimeError(f"docker compose command unavailable ({type(error).__name__})") from error
    if result.returncode:
        raise RuntimeError(f"docker compose command failed (exit {result.returncode})")
    return result.stdout


def _compose_json_lines(value: str) -> list[dict[str, Any]]:
    if not value.strip():
        return []
    try:
        parsed = json.loads(value)
    except json.JSONDecodeError:
        return [json.loads(line) for line in value.splitlines() if line.strip()]
    return parsed if isinstance(parsed, list) else [parsed]


def verify_isolated_compose_project(
    required_services: tuple[str, ...],
    *,
    project_name: str | None = None,
) -> dict[str, Any]:
    name = project_name or os.environ.get("COMPOSE_PROJECT_NAME", "")
    if not re.fullmatch(r"metro-015-[a-z0-9][a-z0-9-]{0,40}", name):
        raise RuntimeError(
            "set COMPOSE_PROJECT_NAME to a unique metro-015-<suffix> project before running"
        )
    config = json.loads(compose("config", "--format", "json"))
    for volume_name, volume in config.get("volumes", {}).items():
        if volume.get("external") is True:
            raise RuntimeError("Compose declares an external volume; refusing fault injection")
        actual_name = volume.get("name", f"{name}_{volume_name}")
        if not actual_name.startswith(f"{name}_"):
            raise RuntimeError("Compose volume is not namespaced to the isolated project")
    for service in config.get("services", {}).values():
        for mount in service.get("volumes", []):
            if mount.get("type") == "bind" and mount.get("read_only") is not True:
                raise RuntimeError("Compose has a writable host bind mount; refusing test execution")
            if mount.get("type") == "volume":
                source = mount.get("source")
                if source not in config.get("volumes", {}):
                    raise RuntimeError("Compose service uses an undeclared volume")
    records = _compose_json_lines(compose("ps", "--all", "--format", "json"))
    if not records:
        raise RuntimeError("the isolated Compose project has no containers")
    wrong_project = [
        record for record in records
        if record.get("Project") not in (None, name)
    ]
    if wrong_project:
        raise RuntimeError("Compose listed a container outside the requested project")
    not_running = [
        record
        for record in records
        if record.get("State") and str(record["State"]).lower() != "running"
    ]
    if not_running:
        raise RuntimeError("all isolated Compose services must be running before the suite")
    counts = {
        service: sum(record.get("Service") == service for record in records)
        for service in required_services
    }
    invalid_counts = {service: count for service, count in counts.items() if count != 1}
    if invalid_counts:
        raise RuntimeError(f"expected exactly one container per required service: {invalid_counts}")
    return {"project": name, "services": counts}


def verify_local_docker_context() -> None:
    context_override = os.environ.get("DOCKER_CONTEXT")
    host_override = os.environ.get("DOCKER_HOST")
    if not context_override and host_override:
        if not host_override.startswith(("npipe://", "unix://")):
            raise RuntimeError("015 destructive checks require a local Docker daemon")
        return
    try:
        if context_override:
            context = context_override
        else:
            context_result = subprocess.run(
                ["docker", "context", "show"],
                check=False,
                capture_output=True,
                text=True,
                timeout=10,
            )
            if context_result.returncode:
                raise RuntimeError("could not identify the Docker context")
            context = context_result.stdout.strip()
        endpoint_result = subprocess.run(
            [
                "docker",
                "context",
                "inspect",
                "--format",
                "{{json .Endpoints.docker.Host}}",
                context,
            ],
            check=False,
            capture_output=True,
            text=True,
            timeout=10,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise RuntimeError(f"could not verify the Docker context ({type(error).__name__})") from error
    if endpoint_result.returncode:
        raise RuntimeError("could not verify the Docker context endpoint")
    try:
        endpoint = json.loads(endpoint_result.stdout.strip())
    except json.JSONDecodeError as error:
        raise RuntimeError("Docker returned an invalid context endpoint") from error
    if not isinstance(endpoint, str) or not endpoint.startswith(("npipe://", "unix://")):
        raise RuntimeError("015 destructive checks require a local Docker daemon")


def verify_loopback_service_ports(ports: dict[str, int]) -> None:
    config = json.loads(compose("config", "--format", "json"))
    for service, port in ports.items():
        records = _compose_json_lines(compose("ps", "--format", "json", service))
        if len(records) != 1:
            raise RuntimeError(f"expected exactly one running container for {service}")
        record = records[0]
        if record.get("Project") not in (None, os.environ.get("COMPOSE_PROJECT_NAME")):
            raise RuntimeError(f"{service} is not in the selected Compose project")
        expected_image = config.get("services", {}).get(service, {}).get("image")
        if expected_image and record.get("Image") != expected_image:
            raise RuntimeError(f"{service} image does not match the selected Compose configuration")
        publishers = record.get("Publishers") or []
        loopback_port = False
        for publisher in publishers:
            try:
                published_port = int(publisher.get("PublishedPort") or 0)
            except (TypeError, ValueError):
                continue
            if (
                published_port == port
                and publisher.get("URL") in {"127.0.0.1", "localhost"}
            ):
                loopback_port = True
                break
        if not loopback_port:
            raise RuntimeError(f"{service} is not published on the expected loopback port")
