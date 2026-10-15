import fcntl
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ci_lib.scheduler import coordinate


class QueueCoordinator(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.directory = self.root / "runs/ci-test"
        (self.directory / "input").mkdir(parents=True)
        (self.directory / "input/spec.json").write_text(json.dumps({"id": "ci-test"}))
        self.config = {"state": str(self.root)}

    def test_prepared_inputs_are_not_implicitly_submitted(self):
        with patch("ci_lib.scheduler.results.observe") as observe:
            coordinate(self.config, once=True)
            observe.assert_not_called()

    def test_enqueued_run_is_recovered_without_its_original_client(self):
        (self.directory / "queued.json").write_text("{}")
        with patch("ci_lib.scheduler.results.observe", return_value={"terminal": False, "outcome": "queued"}), \
                patch("ci_lib.scheduler.executor.launch") as launch:
            coordinate(self.config, once=True)
            launch.assert_called_once_with(self.config, "ci-test")

    def test_collection_precedes_cleanup(self):
        (self.directory / "submitted.json").write_text("{}")
        order = []
        with patch("ci_lib.scheduler.results.observe", return_value={"terminal": True}), \
                patch("ci_lib.scheduler.results.collect", side_effect=lambda *a: order.append("collect")), \
                patch("ci_lib.scheduler.lifecycle.cleanup", side_effect=lambda *a: order.append("cleanup")):
            coordinate(self.config, once=True)
        self.assertEqual(order, ["collect", "cleanup"])

    def test_only_one_coordinator_owns_the_queue(self):
        with (self.root / ".coordinator.lock").open("a") as lease:
            fcntl.flock(lease, fcntl.LOCK_EX)
            coordinate(self.config, once=True)
        self.assertFalse((self.root / "coordinator.json").exists())
