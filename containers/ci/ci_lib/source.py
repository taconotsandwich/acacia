import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

from .common import Error, run, sha256


# An independent shallow Git repository preserves HEAD and Git's file inventory
# without a live .git pointer into a developer's worktree or copied credentials.
def snapshot(root, destination, mode="commit", revision="HEAD"):
    root, destination = Path(root).resolve(), Path(destination).resolve()
    base = run(["git", "-C", root, "rev-parse", f"{revision}^{{commit}}"]).stdout.strip()
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as temporary:
        checkout = Path(temporary) / "source"
        run(["git", "init", "--quiet", checkout])
        run(["git", "-C", checkout, "-c", "protocol.file.allow=always", "fetch",
             "--quiet", "--depth=1", root.as_uri(), base])
        run(["git", "-C", checkout, "checkout", "--quiet", "--detach", "FETCH_HEAD"])
        if mode == "worktree":
            head = run(["git", "-C", root, "rev-parse", "HEAD"]).stdout.strip()
            if base != head:
                raise Error("worktree snapshots must use the current HEAD")
            for entry in checkout.iterdir():
                if entry.name != ".git":
                    if entry.is_dir() and not entry.is_symlink():
                        shutil.rmtree(entry)
                    else:
                        entry.unlink()
            names = subprocess.check_output(["git", "-C", str(root), "ls-files",
                                             "-z", "--cached", "--others", "--exclude-standard"])
            for raw in sorted(set(names.split(b"\0")) - {b""}):
                name = Path(os.fsdecode(raw))
                # Nested worktrees and submodules require their own explicit
                # source contract, rather than accidentally archiving live Git.
                if name.is_absolute() or ".." in name.parts or ".git" in name.parts:
                    raise Error(f"unsafe snapshot path: {name}")
                source, target = root / name, checkout / name
                if not source.exists() and not source.is_symlink():
                    continue
                if source.is_dir():
                    raise Error(f"nested repository is not a snapshot file: {name}")
                if source.is_symlink():
                    resolved = source.resolve()
                    if not resolved.is_relative_to(root):
                        raise Error(f"symlink leaves the source tree: {name}")
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(source, target, follow_symlinks=False)
        elif mode != "commit":
            raise Error(f"unknown source mode: {mode}")
        # Hooks/templates and FETCH_HEAD can contain host paths. None are needed
        # by Git-based inventory, source identity, or ordinary build commands.
        shutil.rmtree(checkout / ".git/hooks", ignore_errors=True)
        (checkout / ".git/FETCH_HEAD").unlink(missing_ok=True)
        with tarfile.open(destination, "w") as archive:
            archive.add(checkout, arcname="source", recursive=True)
    return {"mode": mode, "revision": base, "sha256": sha256(destination)}


def extract(archive, destination, expected):
    if sha256(archive) != expected:
        raise Error("source archive does not match the recorded digest")
    with tarfile.open(archive) as stream:
        for member in stream.getmembers():
            if not member.name.startswith("source/") and member.name != "source":
                raise Error(f"unexpected archive member: {member.name}")
        # Python's data filter rejects absolute paths, escaping links and devices.
        stream.extractall(destination, filter="data")
