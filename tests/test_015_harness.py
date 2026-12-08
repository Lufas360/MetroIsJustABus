"""Unit tests for feature 015 report and load-result classification."""

import sys
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))

import failure_load_common as harness  # noqa: E402


class FailureLoadHarnessTest(unittest.TestCase):
    def test_report_contains_contract_fields_and_redacts_secrets(self):
        report = harness.build_report(
            suite="load",
            revision="test-sha",
            environment="local-compose",
            started_at="2026-12-08T10:00:00Z",
            finished_at="2026-12-08T10:05:00Z",
            configuration={"password": "do-not-store", "workers": 100},
            checks=[
                harness.check_result(
                    "sample",
                    "passed",
                    expected={"count": 1},
                    observed={"count": 1, "access_token": "do-not-store"},
                )
            ],
            summary={},
            run_id="stable-run-id",
        )

        self.assertEqual(
            set(report),
            {
                "schema_version",
                "run_id",
                "suite",
                "revision",
                "environment",
                "started_at",
                "finished_at",
                "configuration",
                "status",
                "checks",
                "summary",
            },
        )
        self.assertEqual(report["status"], "passed")
        self.assertEqual(report["configuration"]["password"], "[REDACTED]")
        self.assertEqual(
            report["checks"][0]["observed"]["access_token"], "[REDACTED]"
        )

    def test_failed_check_takes_precedence_over_unverified(self):
        checks = [
            harness.check_result("blocked", "unverified", reason="dependency unavailable"),
            harness.check_result("assertion", "failed", reason="threshold missed"),
        ]
        self.assertEqual(harness.report_status(checks), "failed")
        self.assertEqual(harness.exit_code("failed"), 1)

    def test_unverified_without_failure_has_distinct_exit_code(self):
        checks = [harness.check_result("samples", "unverified", reason="too few samples")]
        self.assertEqual(harness.report_status(checks), "unverified")
        self.assertEqual(harness.exit_code("unverified"), 2)

    def test_unknown_revision_cannot_be_reported_as_passed(self):
        report = harness.build_report(
            suite="failure-recovery",
            revision="unknown",
            environment="local-compose",
            started_at="2026-12-08T10:00:00Z",
            finished_at="2026-12-08T10:05:00Z",
            configuration={},
            checks=[harness.check_result("scenario", "passed")],
            summary={},
        )
        self.assertEqual(report["status"], "unverified")
        self.assertEqual(report["checks"][-1]["check_id"], "tested-revision")

    def test_nearest_rank_percentiles(self):
        values = list(range(1, 101))
        self.assertEqual(harness.percentile_ms(values, 50), 50)
        self.assertEqual(harness.percentile_ms(values, 95), 95)
        self.assertEqual(harness.percentile_ms(values, 99), 99)

    def test_closed_loop_operation_cycle_has_exact_proportions(self):
        self.assertEqual(
            harness.operation_mix_counts(100),
            {"read": 50, "validation": 25, "purchase": 25},
        )
        self.assertEqual(
            sum(harness.operation_mix_counts(101).values()),
            101,
        )

    def test_recovery_classification_covers_boundaries_and_blocked_runs(self):
        self.assertEqual(harness.recovery_result("recovery", 60)["status"], "passed")
        self.assertEqual(harness.recovery_result("recovery", 60.01)["status"], "failed")
        self.assertEqual(
            harness.recovery_result(
                "recovery",
                None,
                blocked_reason="dependency unavailable",
            )["status"],
            "unverified",
        )

    def test_durable_effect_classification_detects_loss_and_duplicates(self):
        self.assertEqual(
            harness.durable_effect_result(
                "event",
                expected_count=1,
                observed_count=1,
            )["status"],
            "passed",
        )
        self.assertEqual(
            harness.durable_effect_result(
                "event",
                expected_count=1,
                observed_count=0,
            )["status"],
            "failed",
        )
        self.assertEqual(
            harness.durable_effect_result(
                "event",
                expected_count=1,
                observed_count=1,
                duplicate_count=1,
            )["status"],
            "failed",
        )
        self.assertEqual(
            harness.durable_effect_result(
                "event",
                expected_count=1,
                observed_count=None,
                blocked_reason="database unavailable",
            )["status"],
            "unverified",
        )

    def test_load_thresholds_accept_exact_boundaries(self):
        samples = {
            "read": [500.0] * 1000,
            "validation": [1000.0] * 1000,
            "purchase": [3000.0] * 1000,
        }
        checks = harness.evaluate_load_results(
            samples,
            attempted_operations=10000,
            failed_operations=100,
            max_position_age_seconds=10.0,
        )
        self.assertTrue(all(check["status"] == "passed" for check in checks))

    def test_load_thresholds_fail_excess_errors_latency_and_stale_positions(self):
        samples = {
            "read": [501.0] * 1000,
            "validation": [1000.0] * 1000,
            "purchase": [3000.0] * 1000,
        }
        checks = harness.evaluate_load_results(
            samples,
            attempted_operations=10000,
            failed_operations=101,
            max_position_age_seconds=10.01,
        )
        by_id = {check["check_id"]: check for check in checks}
        self.assertEqual(by_id["passenger-error-rate"]["status"], "failed")
        self.assertEqual(by_id["read-p95"]["status"], "failed")
        self.assertEqual(by_id["position-age"]["status"], "failed")

    def test_load_measurements_with_insufficient_samples_are_unverified(self):
        checks = harness.evaluate_load_results(
            {"read": [1.0], "validation": [], "purchase": [1.0] * 1000},
            attempted_operations=1,
            failed_operations=0,
            max_position_age_seconds=None,
        )
        by_id = {check["check_id"]: check for check in checks}
        self.assertEqual(by_id["read-p95"]["status"], "unverified")
        self.assertEqual(by_id["validation-p95"]["status"], "unverified")
        self.assertEqual(by_id["position-age"]["status"], "unverified")


if __name__ == "__main__":
    unittest.main()
