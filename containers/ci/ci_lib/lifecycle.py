import json
from pathlib import Path
import time

from .artifacts import inventory
from .common import Error, atomic_json, kube, lock, read_json, run, run_at
from . import results


def available(config, spec):
    used_cpu = used_memory = used_runs = 0
    for path in (Path(config["state"]) / "runs").glob("*/input/spec.json"):
        other = read_json(path)
        if other["id"] == spec["id"]:
            continue
        state = results.observe(config, other["id"])
        if not state["terminal"] and state["outcome"] == "running":
            used_cpu += other["cpus"]
            used_memory += other["memory_mib"]
            used_runs += 1
    for path in (Path(config["state"]) / "stages").glob("*/stage.json"):
        stage = read_json(path)
        if stage["phase"] != "cleaned" and stage["id"] != spec["id"]:
            used_cpu += 1
            used_memory += 512
    return (used_runs < config["max_runs"] and used_cpu + spec["cpus"] <= config["cpus"]
            and used_memory + spec["memory_mib"] <= config["memory_mib"])


def cancel(config, name):
    directory = run_at(config, name)
    with lock(Path(config["state"]) / ".admission.lock"), lock(directory / ".launch.lock"):
        state = results.observe(config, name)
        if state["terminal"]:
            return results.collect(config, name)
        spec = read_json(directory / "input/spec.json")
        atomic_json(directory / "cancelled.json", {"requested_at": time.time()})
        if state["outcome"] == "queued":
            return results.collect(config, name)
        evidence = directory / "results/controller"
        evidence.mkdir(exist_ok=True)
        atomic_json(evidence / "before-cancel.json", state)
        if spec["backend"] == "kubernetes":
            pods = json.loads(kube(config, "get", "pods", "-n", config["namespace"],
                                  "-l", f"acacia.ci.run={name}", "-o", "json").stdout)
            atomic_json(evidence / "cancel-pods.json", pods)
            for pod in pods["items"]:
                log = kube(config, "logs", pod["metadata"]["name"], "-n", config["namespace"],
                           "-c", "worker", check=False)
                (evidence / f"{pod['metadata']['name']}-cancel.log").write_text(log.stdout + log.stderr)
            kube(config, "delete", "job", name, "-n", config["namespace"],
                 "--ignore-not-found", "--cascade=foreground", "--wait=false")
        else:
            run(["podman", "stop", "--time", "20", name])
        return results.observe(config, name)


def cleanup(config, name):
    directory = run_at(config, name)
    with lock(directory / ".cleanup.lock"):
        receipt = directory / "retained.json"
        if not receipt.exists():
            raise Error("collect terminal results before cleaning up execution resources")
        retained = read_json(receipt)
        if retained.get("terminal") is not True or retained.get("files") != inventory(directory / "results"):
            raise Error("retained evidence is incomplete or changed; cleanup refused")
        spec = read_json(directory / "input/spec.json")
        # Observe checks ownership unless the retained receipt short-circuits it;
        # check the live object again before deletion, independent of that receipt.
        if spec["backend"] == "kubernetes":
            response = kube(config, "get", "job", name, "-n", config["namespace"],
                            "-o", "json", "--ignore-not-found")
            if response.stdout.strip():
                obj = json.loads(response.stdout)
                if obj["metadata"].get("labels", {}).get("acacia.ci.owner") != config["owner"]:
                    raise Error("refusing to delete an unrelated Job")
                kube(config, "delete", "job", name, "-n", config["namespace"], "--wait=true", "--timeout=60s")
        else:
            response = run(["podman", "container", "inspect", name], check=False)
            if response.returncode == 0:
                obj = json.loads(response.stdout)[0]
                if obj["Config"].get("Labels", {}).get("acacia.ci.owner") != config["owner"]:
                    raise Error("refusing to delete an unrelated container")
                if obj["State"]["Running"]:
                    raise Error("refusing to remove a running worker")
                run(["podman", "rm", "--volumes", name])
        atomic_json(directory / "cleaned.json", {"cleaned_at": time.time()})
        return {"id": name, "outcome": retained["outcome"], "cleaned": True,
                "results": str(directory / "results")}


def logs(directory, offsets):
    for path in sorted((Path(directory) / "results").glob("*/*.log")):
        offset = offsets.get(path, 0)
        with path.open("rb") as stream:
            stream.seek(offset)
            content = stream.read()
            offsets[path] = stream.tell()
        if content:
            print(f"[{path.parent.name}/{path.name}]", flush=True)
            print(content.decode(errors="replace"), end="", flush=True)


def wait(config, name, timeout=0, follow=False):
    from .executor import launch
    start, offsets = time.monotonic(), {}
    directory = run_at(config, name)
    while True:
        state = results.observe(config, name)
        if follow:
            logs(directory, offsets)
        if state["terminal"]:
            return results.collect(config, name)
        if state["outcome"] == "queued":
            launch(config, name)
        if timeout and time.monotonic() - start >= timeout:
            raise Error("client wait timed out; the recorded run remains available for reconnect or cancellation")
        time.sleep(1)
