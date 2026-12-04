"""Unit tests for deploy/promote/resolve-tested-build.py (ADR 0005): production promotes only the
develop build that staging validated, never a rebuild or an untested main commit."""
import importlib.util
import pathlib
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parents[1] / "deploy" / "promote" / "resolve-tested-build.py"
spec = importlib.util.spec_from_file_location("resolve_tested_build", SCRIPT)
promote = importlib.util.module_from_spec(spec)
spec.loader.exec_module(promote)

DEV = "d" * 40
MAIN = "m" * 40
OLD_MAIN = "o" * 40


def commit(sha, tree, parents=()):
    return {"sha": sha, "commit": {"tree": {"sha": tree}}, "parents": [{"sha": p} for p in parents]}


def run(run_id, number=1, **overrides):
    base = {"id": run_id, "run_number": number, "head_sha": DEV, "head_branch": "develop",
            "event": "push", "path": ".github/workflows/ci.yml", "conclusion": "success"}
    base.update(overrides)
    return base


def staging(conclusion="success"):
    return lambda _run_id: [{"name": "Rust checks", "conclusion": "success"},
                            {"name": "Deploy development", "conclusion": conclusion}]


def artifacts(*names, expired=False):
    return lambda _run_id: [{"name": n, "expired": expired} for n in names]


class ReleasedCommit(unittest.TestCase):
    def test_merge_commit_releases_its_second_parent(self):
        self.assertEqual(promote.released_commit(commit(MAIN, "t", (OLD_MAIN, DEV))), DEV)

    def test_fast_forward_releases_the_commit_itself(self):
        self.assertEqual(promote.released_commit(commit(DEV, "t", (OLD_MAIN,))), DEV)


class Choose(unittest.TestCase):
    main = commit(MAIN, "tree-1", (OLD_MAIN, DEV))
    dev = commit(DEV, "tree-1", ("x" * 40,))

    def test_promotes_the_staging_validated_develop_build(self):
        sha, run_id = promote.choose(self.main, self.dev, [run(7)], staging(),
                                     artifacts(f"deployment-{DEV}"))
        self.assertEqual((sha, run_id), (DEV, 7))

    def test_refuses_when_main_contains_anything_staging_did_not_test(self):
        changed = commit(MAIN, "tree-2", (OLD_MAIN, DEV))
        with self.assertRaisesRegex(promote.Refused, "release only what staging tested"):
            promote.choose(changed, self.dev, [run(7)], staging(), artifacts(f"deployment-{DEV}"))

    def test_refuses_without_a_successful_develop_push_run(self):
        for bad in (run(7, conclusion="failure"), run(7, head_branch="feature"),
                    run(7, event="pull_request"), run(7, path=".github/workflows/other.yml")):
            with self.subTest(bad=bad), self.assertRaisesRegex(promote.Refused, "no successful develop"):
                promote.choose(self.main, self.dev, [bad], staging(), artifacts(f"deployment-{DEV}"))

    def test_refuses_when_staging_deploy_did_not_succeed(self):
        for conclusion in ("skipped", "failure"):
            with self.subTest(conclusion=conclusion), self.assertRaises(promote.Refused):
                promote.choose(self.main, self.dev, [run(7)], staging(conclusion),
                               artifacts(f"deployment-{DEV}"))

    def test_refuses_when_the_bundle_expired(self):
        with self.assertRaisesRegex(promote.Refused, "unexpired"):
            promote.choose(self.main, self.dev, [run(7)], staging(),
                           artifacts(f"deployment-{DEV}", expired=True))

    def test_prefers_the_newest_valid_run(self):
        jobs = {7: [{"name": "Deploy development", "conclusion": "success"}],
                9: [{"name": "Deploy development", "conclusion": "success"}]}
        sha, run_id = promote.choose(self.main, self.dev, [run(7, number=3), run(9, number=4)],
                                     jobs.get, artifacts(f"deployment-{DEV}"))
        self.assertEqual(run_id, 9)


if __name__ == "__main__":
    unittest.main()
