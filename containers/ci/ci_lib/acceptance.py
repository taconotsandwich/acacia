import json
from pathlib import Path
import shutil
import time

from .common import Error, atomic_json, identity, kube, read_json, run, run_at, sha256
from . import executor, infrastructure, lifecycle, results, spec as specifications


def fixture(directory):
    directory.mkdir(parents=True)
    files = {
        "Cargo.toml": '[package]\nname = "acacia-ci-probe"\nversion = "0.1.0"\nedition = "2021"\n',
        "Cargo.lock": 'version = 4\n[[package]]\nname = "acacia-ci-probe"\nversion = "0.1.0"\n',
        "src/lib.rs": 'pub fn answer() -> u32 { 42 }\n',
        "tests/smoke.rs": '#[test] fn runs() { assert_eq!(acacia_ci_probe::answer(), 42); '
                          'std::fs::write("report.txt", "verified\\n").unwrap(); '
                          'std::thread::sleep(std::time::Duration::from_secs(2)); }\n',
        ".gitignore": 'target/\nreport.txt\n',
        "justfile": '''set positional-arguments
check *args:
    #!/usr/bin/env bash
    exec .config/just/run-steps justfile check "$@"
plan *args:
    #!/usr/bin/env bash
    exec .config/just/run-steps justfile plan "$@"
[group("pilot")]
[metadata("id=pilot.build", "timeout=120")]
build:
    cargo build --offline --locked --lib
[group("pilot")]
[metadata("id=pilot.test", "timeout=120", "kind=libtest")]
test: build
    cargo test --offline --locked --test smoke -- --test-threads=1
'''}
    for name, content in files.items():
        path = directory / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    scripts = Path(__file__).resolve().parents[3] / ".config/just"
    target = directory / ".config/just"
    target.mkdir(parents=True)
    for name in ("run-steps", "run-steps-exec"):
        shutil.copy2(scripts / name, target / name)
    run(["git", "init", "--quiet", directory])
    run(["git", "-C", directory, "add", "."])
    run(["git", "-C", directory, "-c", "user.name=CI fixture", "-c", "user.email=ci@example.invalid",
         "commit", "--quiet", "-m", "Create verification fixture"])


def cached(config, name):
    stats = next((run_at(config, name) / "results").glob("*/sccache.json"))
    return sum(read_json(stats)["stats"]["cache_hits"]["counts"].values())


def verify(config, image, recreate=False):
    name = identity("verify")
    root = Path(config["state"]) / "checks" / name
    fixture(root / "source")
    report = {"id": name, "checks": [], "complete": False}

    def record(label, value):
        report["checks"].append({"check": label, **value})
        atomic_json(root / "result.json", report)
        print(f"verified {label}", flush=True)

    first = executor.submit(config, root / "source", image, tiers=["pilot"], artifacts=["report.txt"],
                            cache_prefix=name, deadline=180)
    result = lifecycle.wait(config, first["id"], timeout=300)
    if result["outcome"] != "passed":
        raise Error(f"verification fixture failed: {first['id']}")
    record("verifier dependencies and artifacts", {"run": first["id"]})
    lifecycle.cleanup(config, first["id"])

    pair = [specifications.repeat(config, first["id"]) for _ in range(2)]
    for spec in pair:
        executor.launch(config, spec["id"])
        executor.launch(config, spec["id"])  # reconnect must not submit twice
    windows = []
    for spec in pair:
        result = lifecycle.wait(config, spec["id"], timeout=300)
        if result["outcome"] != "passed" or cached(config, spec["id"]) < 1:
            raise Error(f"independent shared-cache worker failed: {spec['id']}")
        attempt = result["attempts"][0]
        windows.append((attempt["started"], attempt["finished"]))
        lifecycle.cleanup(config, spec["id"])
    if max(start for start, end in windows) >= min(end for start, end in windows):
        raise Error("the two independent workers did not overlap")
    record("concurrent isolated workers and cache reuse", {"runs": [s["id"] for s in pair]})

    cases = [("failed", 180, 1024,
              "from pathlib import Path; Path('report.txt').write_text('failure evidence'); raise SystemExit(7)"),
             ("timed-out", 3, 1024, "import time; print('timeout evidence', flush=True); time.sleep(120)"),
             ("infrastructure-failed", 180, 192,
              "print('OOM evidence', flush=True); data = bytearray(512 * 1024 * 1024)")]
    for expected, deadline, memory, command in cases:
        spec = specifications.repeat(config, first["id"])
        spec.update(command=["python3", "-c", command], deadline=deadline, memory_mib=memory, cpus=1)
        directory = run_at(config, spec["id"])
        atomic_json(directory / "input/spec.json", spec)
        executor.launch(config, spec["id"])
        result = lifecycle.wait(config, spec["id"], timeout=300)
        if result["outcome"] != expected:
            raise Error(f"expected {expected}, got {result['outcome']}: {spec['id']}")
        if not list((directory / "results").glob("*/*.log")):
            raise Error("failure evidence was lost")
        lifecycle.cleanup(config, spec["id"])
        record(expected, {"run": spec["id"]})

    for backend in ("kubernetes", "podman"):
        spec = specifications.repeat(config, first["id"], backend=backend)
        spec["command"] = ["python3", "-c", "import time; print('cancel evidence', flush=True); time.sleep(120)"]
        directory = run_at(config, spec["id"])
        atomic_json(directory / "input/spec.json", spec)
        executor.launch(config, spec["id"])
        until = time.monotonic() + 120
        while not any("cancel evidence" in p.read_text() for p in (directory / "results").glob("*/workload-0.log")):
            if time.monotonic() >= until:
                raise Error(f"cancellation fixture never started: {spec['id']}")
            time.sleep(0.5)
        lifecycle.cancel(config, spec["id"])
        result = lifecycle.wait(config, spec["id"], timeout=120)
        if result["outcome"] != "cancelled":
            raise Error(f"cancellation was misclassified: {spec['id']}")
        lifecycle.cleanup(config, spec["id"])
        record(f"{backend} cancellation retains evidence", {"run": spec["id"]})

    if recreate:
        receipt = run_at(config, first["id"]) / "retained.json"
        before = sha256(receipt)
        infrastructure.down(config)
        config = infrastructure.up(config["state"])
        if sha256(receipt) != before:
            raise Error("cluster recreation changed retained results")
        spec = specifications.repeat(config, first["id"])
        executor.launch(config, spec["id"])
        result = lifecycle.wait(config, spec["id"], timeout=600)
        if result["outcome"] != "passed" or cached(config, spec["id"]) < 1:
            raise Error("cache or image storage did not survive cluster recreation")
        lifecycle.cleanup(config, spec["id"])
        record("cluster recreation preserves results, images and cache", {"run": spec["id"]})
    report["complete"] = True
    report["source_run"] = first["id"]
    atomic_json(root / "result.json", report)
    return report
