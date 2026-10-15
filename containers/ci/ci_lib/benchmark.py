from pathlib import Path
import time

from .common import atomic_json, identity, read_json, run_at
from . import executor, lifecycle, spec as specifications


def compare(config, source_run):
    name = identity("bench")
    report = {"id": name, "source_run": source_run, "runs": [], "complete": False}
    path = Path(config["state"]) / "benchmarks" / f"{name}.json"
    atomic_json(path, report)
    # A fresh Redis key prefix gives each executor an equally cold compiler
    # cache without flushing anybody else's cache. Second workers reuse it.
    # Each worker executes twice to measure reuse of its own build directory.
    for backend in ("podman", "kubernetes"):
        prefix = f"{name}-{backend}"
        for temperature in ("cold-worker", "shared-cache-worker"):
            spec = specifications.repeat(config, source_run, backend=backend,
                                         cache_prefix=prefix, iterations=2)
            started = time.monotonic()
            executor.launch(config, spec["id"])
            result = lifecycle.wait(config, spec["id"], timeout=spec["deadline"] + 300)
            elapsed = time.monotonic() - started
            attempts = result["attempts"]
            record = {"id": spec["id"], "backend": backend, "temperature": temperature,
                      "source": spec["source"], "image": spec["image"], "outcome": result["outcome"],
                      "elapsed_seconds": elapsed, "attempts": attempts, "cache": []}
            for attempt in attempts:
                directory = run_at(config, spec["id"]) / "results" / attempt["attempt"]
                record["cache"].append(read_json(directory / "sccache.json"))
            report["runs"].append(record)
            atomic_json(path, report)
            lifecycle.cleanup(config, spec["id"])
            if result["outcome"] != "passed":
                return report
    report["complete"] = True
    atomic_json(path, report)
    return report
