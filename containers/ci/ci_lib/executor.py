import json
from pathlib import Path
import uuid

from .common import Error, atomic_json, kube, lock, read_json, run, run_at
from .manifests import job
from . import spec as specifications


def submit(config, root, image, **options):
    if options.get("cpus", 2) > config["cpus"] or options.get("memory_mib", 4096) > config["memory_mib"]:
        raise Error("a worker cannot exceed the configured CI resource budget")
    spec = specifications.create(root, Path(config["state"]) / "runs", image, **options)
    launch(config, spec["id"])
    return spec


def launch(config, name):
    directory = run_at(config, name)
    with lock(Path(config["state"]) / ".admission.lock"), lock(directory / ".launch.lock"):
        spec = read_json(directory / "input/spec.json")
        if (directory / "cancelled.json").exists() or (directory / "retained.json").exists():
            return name
        atomic_json(directory / "queued.json", {"id": name})
        if spec["backend"] == "kubernetes":
            manifest = job(config, spec)
            atomic_json(directory / "job.json", manifest)
            # create, rather than apply, ensures reconnect never changes a Job.
            existing = kube(config, "get", "job", name, "-n", config["namespace"],
                            "-o", "json", "--ignore-not-found")
            if existing.stdout.strip():
                return name
            from .lifecycle import available
            if not available(config, spec):
                return name
            kube(config, "create", "-f", "-", input=json.dumps(manifest))
        else:
            existing = run(["podman", "container", "exists", name], check=False)
            if existing.returncode == 0:
                return name
            from .lifecycle import available
            if not available(config, spec):
                return name
            run_podman(config, directory, spec)
        atomic_json(directory / "submitted.json", {"id": name, "backend": spec["backend"]})
        return name


def run_podman(config, directory, spec):
    attempt = str(uuid.uuid4())
    argv = ["podman", "run", "-d", "--init", "--name", spec["id"],
            "--label", f"acacia.ci.owner={config['owner']}", "--network", "kind",
            "--cpus", str(spec["cpus"]), "--memory", f"{spec['memory_mib']}m",
            "--timeout", str(spec["deadline"] + 60), "--read-only", "--read-only-tmpfs=false",
            "--security-opt", "label=disable", "--volume", "/root", "--volume", "/tmp",
            "--volume", "/var/tmp", "--volume", "/workspace", "--tmpfs", "/run",
            "--volume", f"{directory / 'input'}:/input:ro", "--volume", f"{directory / 'results'}:/results",
            "--env", f"ACACIA_ATTEMPT={attempt}",
            "--env", "RUSTC_WRAPPER=sccache", "--env", "SCCACHE_IDLE_TIMEOUT=0",
            "--env", f"SCCACHE_REDIS_ENDPOINT={config['podman_cache_endpoint']}",
            "--env", f"SCCACHE_REDIS_KEY_PREFIX={spec['cache_prefix']}",
            "--env", "CARGO_INCREMENTAL=0", "--env", "RUST_TEST_THREADS=1",
            "--env", "NEXTEST_TEST_THREADS=1", "--env",
            f"CARGO_BUILD_JOBS={max(1, spec['cpus'] // spec['jobs'])}",
            "--workdir", "/input", spec["image"], "bash", "/input/bootstrap", "just", "--tempdir", "/tmp",
            "--justfile", "/input/recipes/mod.just", "_worker"]
    run(argv)
