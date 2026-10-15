# A host-side queue coordinator, not a Kubernetes operator. One advisory lock
# owns the queue; run specifications are the durable queue, so an interrupted
# coordinator can reconstruct all state from the execution backends.
import fcntl
import os
from pathlib import Path
import subprocess
import sys
import time

from .common import Error, atomic_json, config_at, read_json
from . import executor, lifecycle, results


def ensure(config):
    directory = Path(config["state"])
    (directory / ".coordinator-stop").unlink(missing_ok=True)
    with (directory / "coordinator.log").open("ab") as log:
        subprocess.Popen([sys.executable, "-m", "ci_lib.scheduler", str(directory)],
                         stdin=subprocess.DEVNULL, stdout=log, stderr=log,
                         start_new_session=True, close_fds=True,
                         env={**os.environ, "PYTHONPATH": str(Path(__file__).resolve().parents[1])})


def coordinate(config, once=False):
    directory = Path(config["state"])
    with (directory / ".coordinator.lock").open("a") as lease:
        try:
            fcntl.flock(lease, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return
        while not (directory / ".coordinator-stop").exists():
            pending = False
            for path in sorted((directory / "runs").glob("*/input/spec.json")):
                run_dir = path.parent.parent
                if (run_dir / "cleaned.json").exists():
                    continue
                if not any((run_dir / marker).exists() for marker in ("queued.json", "submitted.json")):
                    continue
                spec = read_json(path)
                try:
                    state = results.observe(config, spec["id"])
                    if state["terminal"]:
                        results.collect(config, spec["id"])
                        lifecycle.cleanup(config, spec["id"])
                    else:
                        pending = True
                        if state["outcome"] == "queued":
                            executor.launch(config, spec["id"])
                except (Error, OSError, ValueError) as error:
                    pending = True
                    print(f"{spec['id']}: {error}", flush=True)
            atomic_json(directory / "coordinator.json", {"pid": os.getpid(), "checked_at": time.time(),
                                                         "pending": pending})
            if once:
                return
            time.sleep(1 if pending else 3)


def drain(config):
    ensure(config)
    while True:
        paths = (Path(config["state"]) / "runs").glob("*/input/spec.json")
        if all((path.parent.parent / "cleaned.json").exists() for path in paths
               if any((path.parent.parent / marker).exists() for marker in ("queued.json", "submitted.json"))):
            return
        time.sleep(1)


if __name__ == "__main__":
    coordinate(config_at(sys.argv[1]))
