"""A fault-injection harness must target the running tested release, not default tags."""
import importlib.util
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
spec = importlib.util.spec_from_file_location('simulator_e2e', ROOT / 'scripts/simulator_e2e.py')
harness = importlib.util.module_from_spec(spec)
spec.loader.exec_module(harness)


class SimulatorHarnessTest(unittest.TestCase):
    def test_matching_release_and_api_port_are_accepted(self):
        harness.validate_compose_service('gateway', 'metro-gateway:test-sha', 19083,
                                          [{'Image': 'metro-gateway:test-sha', 'Publishers': [{'PublishedPort': 19083}]}])

    def test_default_image_tag_mismatch_is_rejected_before_outage_actions(self):
        with self.assertRaisesRegex(AssertionError, 'IMAGE_TAG'):
            harness.validate_compose_service('gateway', 'metro-gateway:local', 19083,
                                              [{'Image': 'metro-gateway:test-sha', 'Publishers': [{'PublishedPort': 19083}]}])

    def test_another_projects_port_is_rejected(self):
        with self.assertRaisesRegex(AssertionError, 'port differs'):
            harness.validate_compose_service('gateway', 'metro-gateway:test-sha', 19083,
                                              [{'Image': 'metro-gateway:test-sha', 'Publishers': [{'PublishedPort': 8083}]}])
