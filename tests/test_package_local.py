"""NFR-05: packaging preserves the tested tag, checksum and rollback bind mounts."""
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


class PackageTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        (self.root / 'bin').mkdir()
        (self.root / 'scripts').mkdir()
        (self.root / 'deploy/postgres').mkdir(parents=True)
        (self.root / 'deploy/postgres/provision.sql').write_text('-- fixture\n')
        (self.root / 'compose.yaml').write_text('services: {}\n')
        for script in ('deploy.sh', 'smoke.py', 'provision-databases.sh'):
            (self.root / 'scripts' / script).write_text('# fixture\n')
        docker = self.root / 'bin/docker'
        docker.write_text('#!/bin/sh\n'
                          'echo "$*" >> "$PACKAGE_LOG"\n'
                          'if [ "$1 $2 $3" = "compose config --images" ]; then echo "metro-core:$IMAGE_TAG"; fi\n'
                          'if [ "$1" = "save" ]; then echo "image fixture" > "$3"; fi\n')
        docker.chmod(0o755)
        self.sha = 'a' * 40
        self.script = Path(__file__).resolve().parents[1] / 'scripts/package-local.sh'

    def run_package(self, output, sha=None):
        return subprocess.run(['bash', str(self.script), str(output)], cwd=self.root,
                              env={**os.environ, 'PATH': f"{self.root / 'bin'}:{os.environ['PATH']}",
                                   'IMAGE_TAG': self.sha if sha is None else sha,
                                   'PACKAGE_LOG': str(self.root / 'commands.log')},
                              capture_output=True, text=True, timeout=10)

    def test_archive_keeps_tag_checksum_and_required_deployment_files_without_rebuilding(self):
        output = self.root / 'bundle with spaces'
        result = self.run_package(output)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((output / 'source-sha').read_text().strip(), self.sha)
        digest = hashlib.sha256((output / 'images.tar').read_bytes()).hexdigest()
        self.assertEqual((output / 'images.tar.sha256').read_text(), f'{digest}  images.tar\n')
        self.assertTrue((output / 'deploy/postgres/provision.sql').exists())
        self.assertTrue((output / 'scripts/provision-databases.sh').exists())
        self.assertIn('compose.yaml', (output / 'bundle.sha256').read_text())
        self.assertIn('scripts/smoke.py', (output / 'bundle.sha256').read_text())
        commands = (self.root / 'commands.log').read_text()
        self.assertIn(f'metro-core:{self.sha}', commands)
        self.assertNotIn('build', commands)

    def test_existing_output_and_invalid_source_are_rejected_before_runtime_access(self):
        output = self.root / 'existing'
        output.mkdir()
        self.assertNotEqual(self.run_package(output).returncode, 0)
        self.assertNotEqual(self.run_package(self.root / 'new', 'main').returncode, 0)
        self.assertFalse((self.root / 'commands.log').exists())
