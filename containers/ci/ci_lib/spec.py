from pathlib import Path
import re
import shutil

from .common import Error, atomic_json, identity, relative_path
from .source import snapshot


def create(root, runs, image, *, backend="kubernetes", mode="commit", revision="HEAD",
           tiers=None, only=None, command=None, cpus=2, memory_mib=4096,
           disk_mib=16384, jobs=1, deadline=1800, artifacts=(), iterations=1,
           cache_prefix="acacia-ci", name=None):
    if not re.fullmatch(r"[^\s@]+@sha256:[a-f0-9]{64}", image):
        raise Error("worker image must be a registry reference pinned by digest")
    if backend not in ("kubernetes", "podman"):
        raise Error("unknown executor")
    if any(value < 1 for value in (cpus, memory_mib, disk_mib, jobs, deadline, iterations)):
        raise Error("resource budgets, deadline and iterations must be positive")
    if jobs > cpus:
        raise Error("verifier jobs cannot exceed the CPU budget")
    from .common import safe_name
    name = safe_name(name or identity())
    directory = Path(runs) / name
    directory.mkdir(parents=True, exist_ok=False)
    inputs = directory / "input"
    inputs.mkdir()
    (directory / "results").mkdir()
    try:
        source = snapshot(root, inputs / "source.tar", mode, revision)
        spec = {"schema": 1, "id": name, "backend": backend, "source": source,
                "image": image, "tiers": tiers or ["fast"], "only": only or [],
                "command": command, "cpus": cpus, "memory_mib": memory_mib,
                "disk_mib": disk_mib, "jobs": jobs, "deadline": deadline,
                "iterations": iterations, "cache_prefix": cache_prefix,
                "artifacts": [relative_path(path) for path in artifacts]}
        # Freeze worker code alongside the source, even when verifying an older
        # revision that predates this executor. It is mounted read-only.
        shutil.copytree(Path(__file__).parent, inputs / "ci_lib",
                        ignore=shutil.ignore_patterns("__pycache__"))
        bootstrap = Path(__file__).resolve().parents[2] / "fedora/worker"
        shutil.copy2(bootstrap, inputs / "bootstrap")
        atomic_json(inputs / "spec.json", spec)
        return spec
    except BaseException:
        shutil.rmtree(directory)
        raise


def repeat(config, previous, *, backend=None, cache_prefix=None, iterations=None):
    from .common import read_json, run_at
    original = run_at(config, previous)
    spec = read_json(original / "input/spec.json")
    spec["id"], spec["parent_run"] = identity(), previous
    if backend is not None:
        spec["backend"] = backend
    if cache_prefix is not None:
        spec["cache_prefix"] = cache_prefix
    if iterations is not None:
        spec["iterations"] = iterations
    directory = original.parent / spec["id"]
    directory.mkdir()
    shutil.copytree(original / "input", directory / "input")
    (directory / "results").mkdir()
    atomic_json(directory / "input/spec.json", spec)
    return spec
