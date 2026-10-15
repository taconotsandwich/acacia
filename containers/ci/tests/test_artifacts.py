from pathlib import Path
import sys
import tarfile
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ci_lib.artifacts import archive_artifacts, inventory
from ci_lib.common import Error


class Artifacts(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name) / "work"
        self.root.mkdir()
        self.archive = Path(self.tmp.name) / "artifacts.tar"

    def test_records_exact_output_and_missing_files(self):
        (self.root / "report.xml").write_text("<testsuite/>")
        result = archive_artifacts(self.root, self.archive, ["report.xml", "missing"], 1000)
        self.assertEqual(result["missing"], ["missing"])
        with tarfile.open(self.archive) as stream:
            self.assertEqual(stream.extractfile("report.xml").read(), b"<testsuite/>")
        self.assertEqual(len(result["sha256"]), 64)

    def test_rejects_linked_outputs_and_budget_overflow(self):
        (self.root / "escape").symlink_to("/etc/passwd")
        with self.assertRaises(Error):
            archive_artifacts(self.root, self.archive, ["escape"], 1000)
        (self.root / "large").write_bytes(b"x" * 100)
        with self.assertRaises(Error):
            archive_artifacts(self.root, self.archive, ["large"], 10)
        with self.assertRaises(Error):
            inventory(self.root)
