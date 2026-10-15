import json
from pathlib import Path
import sys
import tempfile
import threading
import time
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ci_lib.worker import Worker


class WorkerProcesses(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        inputs = self.root / "input"
        inputs.mkdir()
        (inputs / "spec.json").write_text(json.dumps({"id": "ci-test", "deadline": 30}))
        self.worker = Worker(inputs, self.root / "results", self.root / "workspace")

    def execute(self, code):
        return self.worker.execute([sys.executable, "-c", code], self.root / "log", self.root)

    def test_preserves_output_and_failure_exit_code(self):
        outcome = self.execute("import sys; print('failure evidence'); sys.exit(7)")
        self.assertEqual(outcome, "failed")
        self.assertEqual(self.worker.metrics[-1]["exit_code"], 7)
        self.assertIn("failure evidence", (self.root / "log").read_text())

    def test_plan_diagnostics_do_not_corrupt_json_output(self):
        command = [sys.executable, "-c",
                   "import sys; print('{\"steps\": [1]}'); print('compiler diagnostic', file=sys.stderr)"]
        output, errors = self.root / "plan.json", self.root / "plan.log"
        self.assertEqual(self.worker.execute(command, output, self.root, errors), "passed")
        self.assertEqual(json.loads(output.read_text()), {"steps": [1]})
        self.assertIn("compiler diagnostic", errors.read_text())

    def test_deadline_stops_real_child(self):
        self.worker.until = time.monotonic() + 0.2
        start = time.monotonic()
        self.assertEqual(self.execute("import time; time.sleep(30)"), "timed-out")
        self.assertLess(time.monotonic() - start, 5)
        self.assertIsNotNone(self.worker.child.poll())

    def test_cancellation_is_distinct_from_failure(self):
        timer = threading.Timer(0.2, self.worker.signal, args=(15, None))
        timer.start()
        try:
            self.assertEqual(self.execute("import time; time.sleep(30)"), "cancelled")
            self.assertIsNotNone(self.worker.child.poll())
        finally:
            timer.join()
