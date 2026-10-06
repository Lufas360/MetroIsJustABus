"""Fault-injection checks for the deployment script using a fake container runtime."""
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


class DeploymentTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.bundle = Path(temporary.name)
        self.state = self.bundle / "state"
        self.state.mkdir()
        self.tools = self.bundle / "bin"
        self.tools.mkdir()
        self.old_sha = "a" * 40
        self.new_sha = "b" * 40
        (self.state / "current-sha").write_text(self.old_sha + "\n")
        (self.state / f"compose-{self.old_sha}.yaml").write_text("services: {}\n")
        (self.bundle / "compose.yaml").write_text("services: {}\n")
        data = b"tested image archive placeholder"
        (self.bundle / "images.tar").write_bytes(data)
        digest = hashlib.sha256(data).hexdigest()
        (self.bundle / "images.tar.sha256").write_text(f"{digest}  images.tar\n")
        self.log = self.bundle / "commands.log"
        docker = self.tools / "docker"
        docker.write_text(
            '#!/usr/bin/env bash\n'
            'printf "%s %s\\n" "$IMAGE_TAG" "$*" >> "$MOCK_LOG"\n'
            'if [[ "$*" == *" up "* && "$IMAGE_TAG" == "$FAIL_SHA" ]]; then exit 1; fi\n'
        )
        docker.chmod(0o755)
        python = self.tools / "python3"
        python.write_text('#!/usr/bin/env bash\nexit "${FAIL_SMOKE:-0}"\n')
        python.chmod(0o755)

    def deploy(self, **overrides):
        script = Path(__file__).resolve().parents[1] / "scripts/deploy.sh"
        env = {
            **os.environ,
            "PATH": f"{self.tools}:{os.environ['PATH']}",
            "IMAGE_TAG": self.new_sha,
            "DEPLOY_STATE_DIR": str(self.state),
            "MOCK_LOG": str(self.log),
            "FAIL_SHA": "",
            "FAIL_SMOKE": "0",
            **overrides,
        }
        return subprocess.run(
            ["bash", str(script)], cwd=self.bundle, env=env,
            capture_output=True, text=True, timeout=10,
        )

    def test_success_records_tested_sha(self):
        result = self.deploy()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.state / "current-sha").read_text().strip(), self.new_sha)

    def test_unhealthy_release_restores_previous_configuration(self):
        result = self.deploy(FAIL_SHA=self.new_sha)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(f"compose-{self.old_sha}.yaml", self.log.read_text())
        self.assertEqual((self.state / "current-sha").read_text().strip(), self.old_sha)

    def test_failed_smoke_check_rolls_back(self):
        result = self.deploy(FAIL_SMOKE="1")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(f"compose-{self.old_sha}.yaml", self.log.read_text())
        self.assertEqual((self.state / "current-sha").read_text().strip(), self.old_sha)

    def test_corrupt_archive_is_rejected_before_runtime_changes(self):
        (self.bundle / "images.tar").write_bytes(b"corrupt")
        result = self.deploy()
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(self.log.exists())
        self.assertEqual((self.state / "current-sha").read_text().strip(), self.old_sha)
