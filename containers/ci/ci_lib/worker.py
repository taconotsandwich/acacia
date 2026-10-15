import json
from contextlib import ExitStack
import os
from pathlib import Path
import resource
import signal
import subprocess
import sys
import time
import traceback
import uuid

from .common import Error, atomic_json, read_json
from .source import extract
from .artifacts import archive_artifacts


class Worker:
    def __init__(self, inputs, outputs, workspace):
        self.inputs, self.outputs, self.workspace = map(Path, (inputs, outputs, workspace))
        self.spec = read_json(self.inputs / "spec.json")
        self.attempt = os.environ.get("ACACIA_ATTEMPT", str(uuid.uuid4()))
        self.directory = self.outputs / self.attempt
        self.directory.mkdir(parents=True, exist_ok=False)
        self.started = time.time()
        self.until = time.monotonic() + self.spec["deadline"]
        self.interrupted = False
        self.metrics = []
        self.child = None
        self.disk_bytes = 0

    def signal(self, signum, frame):
        self.interrupted = True
        if self.child and self.child.poll() is None:
            try:
                os.killpg(self.child.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass

    def execute(self, command, log, cwd, stderr_log=None):
        started = time.monotonic()
        with ExitStack() as files:
            stream = files.enter_context(log.open("wb"))
            errors = files.enter_context(stderr_log.open("wb")) if stderr_log else subprocess.STDOUT
            self.child = subprocess.Popen(command, cwd=cwd, stdout=stream, stderr=errors,
                                          start_new_session=True)
            stop_at = None
            reason = None
            disk_check = time.monotonic() + 2
            while self.child.poll() is None:
                now = time.monotonic()
                if now >= disk_check and "disk_mib" in self.spec:
                    paths = [p for p in (self.workspace, Path.home(), Path("/tmp"), Path("/var/tmp")) if p.exists()]
                    usage = subprocess.run(["du", "-sx", "--block-size=1", *map(str, paths)],
                                           capture_output=True, text=True, timeout=10)
                    self.disk_bytes = sum(int(line.split()[0]) for line in usage.stdout.splitlines())
                    disk_check = now + 5
                    if self.disk_bytes > self.spec["disk_mib"] * 1024**2 and stop_at is None:
                        reason = "infrastructure-failed"
                        os.killpg(self.child.pid, signal.SIGTERM)
                        stop_at = now + 10
                if stop_at is None and (self.interrupted or now >= self.until):
                    reason = "cancelled" if self.interrupted else "timed-out"
                    os.killpg(self.child.pid, signal.SIGTERM)
                    stop_at = now + 10
                if stop_at is not None and now >= stop_at:
                    try:
                        os.killpg(self.child.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                time.sleep(0.1)
            code = self.child.wait()
        if self.interrupted:
            reason = "cancelled"
        self.metrics.append({"command": command, "seconds": time.monotonic() - started,
                             "exit_code": code, "reason": reason})
        return reason or ("passed" if code == 0 else "failed")

    def run(self):
        atomic_json(self.directory / "started.json", {"run": self.spec["id"],
                    "attempt": self.attempt, "started": self.started})
        self.workspace.mkdir(parents=True, exist_ok=True)
        extract(self.inputs / "source.tar", self.workspace, self.spec["source"]["sha256"])
        root = self.workspace / "source"
        # The archive owns its Git directory, but container UID mapping can
        # differ from its original owner. Trust only this captured workspace.
        subprocess.run(["git", "config", "--global", "--add", "safe.directory", str(root)], check=True)
        if not self.spec.get("command"):
            selection = [*self.spec["tiers"]]
            for item in self.spec["only"]:
                selection += ["--only", item]
            outcome = self.execute(["just", "plan", *selection, "--json"],
                                   self.directory / "plan.json", root, self.directory / "plan.log")
            if outcome != "passed":
                return outcome if outcome in ("cancelled", "timed-out") else "infrastructure-failed"
            if not read_json(self.directory / "plan.json").get("steps"):
                raise Error("verification plan contains no steps")
        for index in range(self.spec["iterations"]):
            if self.interrupted or time.monotonic() >= self.until:
                return "cancelled" if self.interrupted else "timed-out"
            command = self.spec.get("command")
            if not command:
                command = ["just", "check", *selection, "--jobs", str(self.spec["jobs"]),
                           "--log-dir", str(self.directory / f"steps-{index}")]
            outcome = self.execute(command, self.directory / f"workload-{index}.log", root)
            stats = subprocess.run(["sccache", "--show-stats", "--stats-format", "json"],
                                   capture_output=True, text=True, timeout=10)
            if stats.returncode == 0:
                atomic_json(self.directory / f"sccache-{index}.json", json.loads(stats.stdout))
            if outcome != "passed":
                return outcome
        return "passed"

    def finish(self, outcome, error=None):
        result = {"schema": 1, "run": self.spec["id"], "attempt": self.attempt,
                  "source": self.spec["source"], "image": self.spec["image"],
                  "outcome": outcome, "started": self.started, "finished": time.time(),
                  "metrics": self.metrics, "error": error, "sampled_disk_bytes": self.disk_bytes,
                  "peak_child_rss_kib": resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss}
        try:
            result["peak_memory_bytes"] = int(Path("/sys/fs/cgroup/memory.peak").read_text())
        except (OSError, ValueError):
            result["peak_memory_bytes"] = None
        try:
            events = dict(line.split() for line in Path("/sys/fs/cgroup/memory.events").read_text().splitlines())
            if int(events.get("oom_kill", "0")):
                result["outcome"] = "infrastructure-failed"
                result["error"] = "worker exceeded its memory limit"
        except (OSError, ValueError):
            pass
        root = self.workspace / "source"
        reports = [path.relative_to(root).as_posix() for path in
                   [root / "target/nextest", *root.glob("dotnet/**/TestResults")] if path.exists()]
        artifacts = list(dict.fromkeys([*self.spec.get("artifacts", []), *reports]))
        if artifacts:
            result["artifacts"] = archive_artifacts(self.workspace / "source",
                self.directory / "artifacts.tar", artifacts, self.spec["disk_mib"] * 1024**2)
            if result["artifacts"]["missing"] and outcome == "passed":
                result["outcome"] = "infrastructure-failed"
                result["error"] = "required artifacts were not produced"
        cache = subprocess.run(["sccache", "--show-stats", "--stats-format", "json"],
                               capture_output=True, text=True, timeout=10)
        if cache.returncode == 0:
            try:
                atomic_json(self.directory / "sccache.json", json.loads(cache.stdout))
            except ValueError:
                (self.directory / "sccache.log").write_text(cache.stdout)
        subprocess.run(["sccache", "--stop-server"], capture_output=True, timeout=10)
        atomic_json(self.directory / "result.json", result)
        return result


def main():
    worker = Worker(os.environ.get("ACACIA_INPUT", "/input"),
                    os.environ.get("ACACIA_RESULTS", "/results"),
                    os.environ.get("ACACIA_WORKSPACE", "/workspace"))
    signal.signal(signal.SIGTERM, worker.signal)
    signal.signal(signal.SIGINT, worker.signal)
    try:
        outcome, error = worker.run(), None
    except BaseException:
        outcome, error = "infrastructure-failed", traceback.format_exc()
    try:
        outcome = worker.finish(outcome, error)["outcome"]
    except BaseException:
        atomic_json(worker.directory / "result.json", {"run": worker.spec["id"],
                    "attempt": worker.attempt, "outcome": "infrastructure-failed",
                    "error": traceback.format_exc(), "workload_outcome": outcome})
        outcome = "infrastructure-failed"
    return 0 if outcome == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
