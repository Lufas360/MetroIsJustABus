"""Unit tests for deploy/runner/job-started.sh (ACTIONS_RUNNER_HOOK_JOB_STARTED)."""
import os
from pathlib import Path
import stat
import subprocess
import unittest


REPO_ROOT = Path(__file__).resolve().parents[1]
HOOK_SCRIPT = REPO_ROOT / "deploy/runner/job-started.sh"

ALLOWED_ENV = {
    "GITHUB_REPOSITORY": "Lufas360/MetroIsJustABus",
    "GITHUB_EVENT_NAME": "push",
    "GITHUB_REF": "refs/heads/main",
}


class RunnerJobStartedHookTest(unittest.TestCase):
    def run_hook(self, env_vars):
        env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin")}
        env.update(env_vars)
        return subprocess.run(
            [str(HOOK_SCRIPT)],
            env=env,
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )

    def test_script_is_executable(self):
        mode = HOOK_SCRIPT.stat().st_mode
        self.assertTrue(mode & stat.S_IXUSR, "job-started.sh must be executable")
        self.assertTrue(os.access(HOOK_SCRIPT, os.X_OK))

    def test_allows_push_to_main_in_expected_repository(self):
        result = self.run_hook(ALLOWED_ENV)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")

    def test_rejects_disallowed_events(self):
        for event in ("pull_request", "pull_request_target", "workflow_dispatch"):
            with self.subTest(event=event):
                env = {**ALLOWED_ENV, "GITHUB_EVENT_NAME": event}
                result = self.run_hook(env)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("GITHUB_EVENT_NAME", result.stderr)
                self.assertIn(event, result.stderr)

    def test_rejects_non_main_refs(self):
        for ref in (
            "refs/pull/100/merge",
            "refs/heads/feature",
            "refs/tags/v1",
            "refs/heads/main-copy",
        ):
            with self.subTest(ref=ref):
                env = {**ALLOWED_ENV, "GITHUB_REF": ref}
                result = self.run_hook(env)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("GITHUB_REF", result.stderr)
                self.assertIn(ref, result.stderr)

    def test_staging_host_allows_develop_and_refuses_main(self):
        staging = {"METRO_RUNNER_ALLOWED_REF": "refs/heads/develop"}
        self.assertEqual(self.run_hook({**ALLOWED_ENV, **staging, "GITHUB_REF": "refs/heads/develop"}).returncode, 0)
        self.assertNotEqual(self.run_hook({**ALLOWED_ENV, **staging}).returncode, 0)

    def test_default_host_refuses_develop(self):
        self.assertNotEqual(self.run_hook({**ALLOWED_ENV, "GITHUB_REF": "refs/heads/develop"}).returncode, 0)

    def test_rejects_an_unexpected_configured_ref(self):
        env = {**ALLOWED_ENV, "METRO_RUNNER_ALLOWED_REF": "refs/heads/feature", "GITHUB_REF": "refs/heads/feature"}
        self.assertNotEqual(self.run_hook(env).returncode, 0)

    def test_rejects_wrong_repository(self):
        for repo in (
            "attacker/MetroIsJustABus",
            "Lufas360/OtherRepo",
            "lufas360/MetroIsJustABus",
        ):
            with self.subTest(repo=repo):
                env = {**ALLOWED_ENV, "GITHUB_REPOSITORY": repo}
                result = self.run_hook(env)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("GITHUB_REPOSITORY", result.stderr)
                self.assertIn(repo, result.stderr)

    def test_rejects_unset_environment_variables(self):
        for missing_key in ("GITHUB_REPOSITORY", "GITHUB_EVENT_NAME", "GITHUB_REF"):
            with self.subTest(missing=missing_key):
                env = {k: v for k, v in ALLOWED_ENV.items() if k != missing_key}
                result = self.run_hook(env)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(missing_key, result.stderr)

        with self.subTest(missing="all"):
            result = self.run_hook({})
            self.assertNotEqual(result.returncode, 0)
            for key in ("GITHUB_REPOSITORY", "GITHUB_EVENT_NAME", "GITHUB_REF"):
                self.assertIn(key, result.stderr)

    def test_rejects_empty_environment_variables(self):
        for empty_key in ("GITHUB_REPOSITORY", "GITHUB_EVENT_NAME", "GITHUB_REF"):
            with self.subTest(empty=empty_key):
                env = {**ALLOWED_ENV, empty_key: ""}
                result = self.run_hook(env)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(empty_key, result.stderr)

    def test_does_not_leak_unrelated_secrets_on_rejection(self):
        sentinel = "super-secret-token-value-do-not-leak"
        env = {
            **ALLOWED_ENV,
            "GITHUB_EVENT_NAME": "pull_request",
            "AUTH_SESSION_SECRET": sentinel,
            "QR_SIGNING_SECRET": sentinel,
        }
        result = self.run_hook(env)
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn(sentinel, result.stdout)
        self.assertNotIn(sentinel, result.stderr)


if __name__ == "__main__":
    unittest.main()
