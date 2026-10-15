import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
import uuid


class Error(RuntimeError):
    pass


def run(argv, *, cwd=None, env=None, input=None, check=True):
    result = subprocess.run([str(arg) for arg in argv], cwd=cwd, env=env,
                            input=input, text=True, capture_output=True)
    if check and result.returncode:
        raise Error(f"{argv[0]} failed ({result.returncode}): {result.stderr.strip() or result.stdout.strip()}")
    return result


def read_json(path):
    return json.loads(Path(path).read_text())


def atomic_json(path, value):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        with os.fdopen(fd, "w") as stream:
            json.dump(value, stream, indent=2, sort_keys=True)
            stream.write("\n")
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, path)
        directory = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(directory)
        finally:
            os.close(directory)
    finally:
        Path(temporary).unlink(missing_ok=True)


def sha256(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def identity(prefix="ci"):
    return f"{prefix}-{time.strftime('%Y%m%d-%H%M%S', time.gmtime())}-{uuid.uuid4().hex[:12]}"


def safe_name(value):
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,62}", value):
        raise Error(f"invalid resource name: {value!r}")
    return value


def relative_path(value):
    path = Path(value)
    if not value or path.is_absolute() or any(part in ("..", ".git") for part in path.parts):
        raise Error(f"expected a relative non-Git path: {value!r}")
    if path == Path("."):
        raise Error("the workspace root is not an artifact path")
    return path.as_posix()


@contextlib.contextmanager
def lock(path):
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    with Path(path).open("a") as stream:
        fcntl.flock(stream, fcntl.LOCK_EX)
        yield


def kube(config, *args, input=None, check=True):
    return run(["kubectl", "--kubeconfig", config["kubeconfig"], "--context",
                f"kind-{config['cluster']}", "--request-timeout=30s", *args], input=input, check=check)


def apply(config, obj):
    return kube(config, "apply", "-f", "-", input=json.dumps(obj))


def config_at(state):
    path = Path(state).resolve() / "config.json"
    if not path.exists():
        raise Error(f"initialize CI first: containers/ci/ci --state {state} up")
    return read_json(path)


def run_at(config, name):
    safe_name(name)
    path = Path(config["state"]) / "runs" / name
    if not (path / "input/spec.json").is_file():
        raise Error(f"unknown run: {name}")
    return path
