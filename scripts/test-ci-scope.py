"""Exercise CI decisions with real Git histories and job-result combinations."""

import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location("scope", Path(__file__).with_name("ci-scope.py"))
scope = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(scope)


class ScopeTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.repo = Path(self.temp.name)
        self.git("init", "--initial-branch=main")
        self.git("config", "user.name", "CI fixture")
        self.git("config", "user.email", "ci@example.invalid")
        self.git("config", "commit.gpgsign", "false")
        self.write("README.md", "Initial docs\n")
        self.write("src.rs", "Initial code\n")
        self.base = self.commit()

    def git(self, *args):
        return subprocess.run(
            ["git", *args], cwd=self.repo, capture_output=True, text=True, check=True
        ).stdout.strip()

    def write(self, path, content):
        destination = self.repo / path
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_text(content)

    def commit(self):
        self.git("add", ".")
        self.git("commit", "-m", "Fixture")
        return self.git("rev-parse", "HEAD")

    def request(self, head, base=None):
        return scope.full_validation("pull_request", {
            "pull_request": {"base": {"sha": base or self.base}, "head": {"sha": head}}
        }, self.repo)

    def test_readme_and_nested_docs_skip_full_validation(self):
        self.write("README.md", "Updated docs\n")
        self.write("docs/plans/guide.md", "Guide\n")
        self.assertFalse(self.request(self.commit()))

    def test_mixed_changes_run_full_validation(self):
        self.write("README.md", "Updated docs\n")
        self.write("src.rs", "Updated code\n")
        self.assertTrue(self.request(self.commit()))

    def test_rename_from_code_to_docs_still_runs_validation(self):
        (self.repo / "docs").mkdir()
        self.git("mv", "src.rs", "docs/implementation.md")
        self.assertTrue(self.request(self.commit()))

    def test_pull_request_uses_merge_base_not_new_unrelated_main_changes(self):
        self.git("switch", "-c", "docs")
        self.write("README.md", "Updated docs\n")
        head = self.commit()
        self.git("switch", "main")
        self.write("src.rs", "Unrelated main change\n")
        self.assertFalse(self.request(head, self.commit()))

    def test_push_checks_all_pushed_commits(self):
        self.write("src.rs", "Updated code\n")
        self.commit()
        self.write("README.md", "Updated docs\n")
        self.assertTrue(scope.full_validation("push", {
            "before": self.base, "after": self.commit()
        }, self.repo))

    def test_documentation_only_push_skips_full_validation(self):
        self.write("README.md", "Updated docs\n")
        self.assertFalse(scope.full_validation("push", {
            "before": self.base, "after": self.commit()
        }, self.repo))

    def test_documentation_deletion_skips_full_validation(self):
        (self.repo / "README.md").unlink()
        self.assertFalse(self.request(self.commit()))

    def test_unknown_paths_are_not_documentation(self):
        for path in (".github/workflows/ci.yml", "scripts/check.sh", "Cargo.toml",
                     "ui/README.md", "docs/example.rs", "unknown.txt"):
            with self.subTest(path=path):
                self.assertFalse(scope.documentation(path))

    def test_manual_missing_history_empty_diff_and_new_branch_run_full_validation(self):
        self.assertTrue(scope.full_validation("workflow_dispatch", {}, self.repo))
        self.assertTrue(scope.full_validation("push", {"before": "0" * 40, "after": self.base}, self.repo))
        self.assertTrue(self.request("f" * 40))
        self.assertTrue(self.request(self.base))
        self.assertTrue(scope.full_validation("pull_request", {}, self.repo))


class ResultTests(unittest.TestCase):
    def needs(self, full):
        return {"changes": {"result": "success", "outputs": {"full": str(full).lower()}},
                **{job: {"result": "success" if full else "skipped"}
                   for job in scope.VALIDATION_JOBS}}

    def test_expected_full_and_documentation_results_pass(self):
        self.assertTrue(scope.successful(self.needs(True)))
        self.assertTrue(scope.successful(self.needs(False)))

    def test_failed_cancelled_missing_and_unexpected_skipped_jobs_fail(self):
        for result in ("failure", "cancelled", "skipped", ""):
            needs = self.needs(True)
            needs["check"]["result"] = result
            with self.subTest(result=result):
                self.assertFalse(scope.successful(needs))
        self.assertFalse(scope.successful({}))
        needs = self.needs(False)
        needs["changes"]["result"] = "failure"
        self.assertFalse(scope.successful(needs))
        needs = self.needs(True)
        del needs["check"]
        self.assertFalse(scope.successful(needs))
        needs = self.needs(True)
        needs["additional-validation"] = {"result": "failure"}
        self.assertFalse(scope.successful(needs))


if __name__ == "__main__":
    unittest.main()
