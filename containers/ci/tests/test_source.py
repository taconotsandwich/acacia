import io
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ci_lib.common import Error, sha256
from ci_lib.source import extract, snapshot


class Snapshots(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.base = Path(self.temporary.name)
        self.repo = self.base / "repo"
        self.repo.mkdir()
        self.git("init", "--quiet")
        self.git("config", "user.name", "Test")
        self.git("config", "user.email", "test@example.invalid")
        (self.repo / "tracked").write_text("committed")
        (self.repo / ".gitignore").write_text("target/\n.env\n")
        self.git("add", ".")
        self.git("commit", "--quiet", "-m", "fixture")

    def git(self, *args):
        return subprocess.check_output(["git", "-C", str(self.repo), *args], text=True).strip()

    def capture(self, mode):
        archive = self.base / f"{mode}.tar"
        info = snapshot(self.repo, archive, mode)
        output = self.base / mode
        output.mkdir()
        extract(archive, output, info["sha256"])
        return output / "source", info

    def test_commit_and_worktree_are_independent_with_git_identity(self):
        (self.repo / "tracked").write_text("edited")
        (self.repo / "new").write_text("untracked")
        (self.repo / ".env").write_text("excluded")
        committed, info = self.capture("commit")
        working, _ = self.capture("worktree")
        (self.repo / "tracked").write_text("changed again")
        self.assertEqual((committed / "tracked").read_text(), "committed")
        self.assertFalse((committed / "new").exists())
        self.assertEqual((working / "tracked").read_text(), "edited")
        self.assertEqual((working / "new").read_text(), "untracked")
        self.assertFalse((working / ".env").exists())
        head = subprocess.check_output(["git", "-C", str(working), "rev-parse", "HEAD"], text=True).strip()
        self.assertEqual(head, info["revision"])
        self.assertTrue((working / ".git").is_dir())

    def test_deleted_files_stay_deleted(self):
        (self.repo / "tracked").unlink()
        working, _ = self.capture("worktree")
        self.assertFalse((working / "tracked").exists())

    def test_external_symlink_rejected(self):
        (self.repo / "outside").symlink_to("/etc/passwd")
        with self.assertRaises(Error):
            self.capture("worktree")

    def test_tampered_archive_rejected_before_extraction(self):
        archive = self.base / "bad.tar"
        archive.write_bytes(b"changed")
        with self.assertRaises(Error):
            extract(archive, self.base / "out", "0" * 64)

    def test_archive_cannot_escape_destination(self):
        archive = self.base / "bad.tar"
        with tarfile.open(archive, "w") as stream:
            member = tarfile.TarInfo("source/../../escaped")
            member.size = 1
            stream.addfile(member, io.BytesIO(b"x"))
        with self.assertRaises(tarfile.FilterError):
            extract(archive, self.base / "out", sha256(archive))
        self.assertFalse((self.base / "escaped").exists())
