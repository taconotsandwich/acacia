import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ci_lib.common import Error
from ci_lib.lifecycle import available, cleanup
from ci_lib.results import absent


class Lifecycle(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.config = {"state": str(self.root), "cpus": 4, "memory_mib": 4096, "max_runs": 2}
        self.directory = self.root / "runs/ci-test"
        (self.directory / "input").mkdir(parents=True)
        (self.directory / "results").mkdir()
        self.spec = {"id": "ci-test", "cpus": 3, "memory_mib": 2048, "backend": "podman"}
        (self.directory / "input/spec.json").write_text(json.dumps(self.spec))

    def test_admission_counts_other_executors(self):
        candidate = {"id": "ci-new", "cpus": 2, "memory_mib": 2048, "backend": "kubernetes"}
        with patch("ci_lib.lifecycle.results.observe", return_value={"terminal": False, "outcome": "running"}):
            self.assertFalse(available(self.config, candidate))
        with patch("ci_lib.lifecycle.results.observe", return_value={"terminal": True, "outcome": "passed"}):
            self.assertTrue(available(self.config, candidate))

    def test_cleanup_requires_retention_before_touching_runtime(self):
        with patch("ci_lib.lifecycle.run") as command:
            with self.assertRaisesRegex(Error, "collect terminal"):
                cleanup(self.config, "ci-test")
            command.assert_not_called()
        (self.directory / "retained.json").write_text(json.dumps({"terminal": True, "files": []}))
        (self.directory / "results/changed").write_text("late evidence")
        with patch("ci_lib.lifecycle.run") as command:
            with self.assertRaisesRegex(Error, "incomplete or changed"):
                cleanup(self.config, "ci-test")
            command.assert_not_called()

    def test_missing_execution_is_queued_only_before_submission(self):
        self.assertEqual(absent(self.directory, False)["outcome"], "queued")
        (self.directory / "submitted.json").write_text("{}")
        self.assertEqual(absent(self.directory, False)["outcome"], "infrastructure-failed")
        self.assertEqual(absent(self.directory, True)["outcome"], "cancelled")
