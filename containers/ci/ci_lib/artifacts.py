from pathlib import Path
import tarfile

from .common import Error, relative_path, sha256


def archive_artifacts(root, destination, paths, limit):
    root = Path(root).resolve()
    files, missing, size = [], [], 0
    for value in paths:
        name = relative_path(value)
        path = root / name
        if not path.exists():
            missing.append(name)
            continue
        if not path.resolve().is_relative_to(root):
            raise Error(f"artifact escapes the workspace: {name}")
        entries = [path, *path.rglob("*")] if path.is_dir() else [path]
        for entry in entries:
            if entry.is_symlink():
                raise Error(f"artifact symlinks are not retained: {entry.relative_to(root)}")
            if entry.is_file():
                size += entry.stat().st_size
                if size > limit:
                    raise Error("artifacts exceed the run's disk budget")
                files.append(entry)
    with tarfile.open(destination, "w") as stream:
        for path in sorted(set(files)):
            stream.add(path, arcname=str(path.relative_to(root)), recursive=False)
    return {"path": Path(destination).name, "sha256": sha256(destination),
            "bytes": Path(destination).stat().st_size, "missing": missing}


def inventory(directory):
    directory = Path(directory).resolve()
    files = []
    for path in sorted(directory.rglob("*")):
        if path.is_symlink():
            raise Error(f"result contains a symlink: {path}")
        if path.is_file():
            files.append({"path": str(path.relative_to(directory)), "bytes": path.stat().st_size,
                          "sha256": sha256(path)})
    return files
