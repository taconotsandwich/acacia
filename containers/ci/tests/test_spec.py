import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ci_lib.spec import repeat


class FrozenInputs(unittest.TestCase):
    def test_repeated_backends_use_identical_source_and_worker_code(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            inputs = root / "runs/ci-first/input"
            inputs.mkdir(parents=True)
            (inputs / "spec.json").write_text(json.dumps({"id": "ci-first", "backend": "kubernetes",
                "source": {"revision": "original", "sha256": "digest"}, "iterations": 1}))
            (inputs / "source.tar").write_bytes(b"immutable archive")
            (inputs / "worker.py").write_text("frozen worker")
            config = {"state": str(root)}
            second = repeat(config, "ci-first", backend="podman", iterations=2)
            copied = root / "runs" / second["id"] / "input"
            self.assertEqual(second["source"], {"revision": "original", "sha256": "digest"})
            self.assertEqual(second["backend"], "podman")
            self.assertEqual(second["iterations"], 2)
            self.assertEqual(second["parent_run"], "ci-first")
            self.assertNotEqual(second["id"], "ci-first")
            self.assertEqual((copied / "source.tar").read_bytes(), b"immutable archive")
            self.assertEqual((copied / "worker.py").read_text(), "frozen worker")
            self.assertEqual(json.loads((inputs / "spec.json").read_text())["backend"], "kubernetes")
