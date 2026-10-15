import json
from pathlib import Path
import time

from .artifacts import inventory
from .common import Error, atomic_json, kube, lock, read_json, run, run_at
from .infrastructure import LABEL


def observe(config, name):
    directory = run_at(config, name)
    spec = read_json(directory / "input/spec.json")
    if (directory / "retained.json").exists():
        return read_json(directory / "retained.json")
    cancelled = (directory / "cancelled.json").exists()
    if spec["backend"] == "kubernetes":
        response = kube(config, "get", "job", name, "-n", config["namespace"],
                        "-o", "json", "--ignore-not-found")
        if not response.stdout.strip():
            return absent(directory, cancelled)
        obj = json.loads(response.stdout)
        if obj["metadata"].get("labels", {}).get(LABEL) != config["owner"]:
            raise Error("Job ownership does not match the CI state")
        conditions = obj.get("status", {}).get("conditions", [])
        completed = next((c for c in conditions if c["type"] in ("Complete", "Failed") and c["status"] == "True"), None)
        pods = json.loads(kube(config, "get", "pods", "-n", config["namespace"],
                         "-l", f"acacia.ci.run={name}", "-o", "json").stdout)
        reason = completed.get("reason") if completed else None
        outcome = "timed-out" if reason == "DeadlineExceeded" else "infrastructure-failed"
        runtime_passed = bool(completed and completed["type"] == "Complete")
        evidence = {"job": obj, "pods": pods}
    else:
        response = run(["podman", "container", "inspect", name], check=False)
        if response.returncode:
            return absent(directory, cancelled)
        obj = json.loads(response.stdout)[0]
        if obj["Config"].get("Labels", {}).get(LABEL) != config["owner"]:
            raise Error("container ownership does not match the CI state")
        state = obj["State"]
        completed = state["Status"] in ("exited", "stopped")
        runtime_passed = completed and state["ExitCode"] == 0
        reason = "OOMKilled" if state.get("OOMKilled") else state.get("Error")
        outcome = "infrastructure-failed"
        evidence = {"container": obj}
    attempts = []
    for path in sorted((directory / "results").glob("*/result.json")):
        try:
            attempts.append(read_json(path))
        except ValueError:
            pass
    if not completed:
        return {"id": name, "terminal": False, "outcome": "running", "attempts": attempts, "runtime": evidence}
    if cancelled:
        outcome = "cancelled"
    elif attempts and all(a.get("outcome") == "passed" for a in attempts) and runtime_passed:
        outcome = "passed"
    elif attempts and reason not in ("DeadlineExceeded", "OOMKilled"):
        outcome = next((a.get("outcome", "infrastructure-failed") for a in attempts
                        if a.get("outcome") != "passed"), "infrastructure-failed")
    return {"id": name, "terminal": True, "outcome": outcome, "reason": reason,
            "attempts": attempts, "runtime": evidence}


def absent(directory, cancelled):
    submitted = (directory / "submitted.json").exists()
    return {"id": directory.name, "terminal": submitted or cancelled,
            "outcome": "cancelled" if cancelled else ("infrastructure-failed" if submitted else "queued"),
            "reason": "execution object is absent", "attempts": [read_json(p) for p in
                sorted((directory / "results").glob("*/result.json"))]}


def collect(config, name):
    directory = run_at(config, name)
    with lock(directory / ".collect.lock"):
        if (directory / "retained.json").exists():
            return read_json(directory / "retained.json")
        result = observe(config, name)
        if not result["terminal"]:
            return result
        evidence = directory / "results/controller"
        evidence.mkdir(exist_ok=True)
        atomic_json(evidence / "runtime.json", result.pop("runtime", {}))
        spec = read_json(directory / "input/spec.json")
        if spec["backend"] == "kubernetes":
            response = kube(config, "get", "pods", "-n", config["namespace"],
                            "-l", f"acacia.ci.run={name}", "-o", "json")
            for pod in json.loads(response.stdout)["items"]:
                for container in ("seed-home", "worker"):
                    log = kube(config, "logs", pod["metadata"]["name"], "-n", config["namespace"],
                               "-c", container, check=False)
                    (evidence / f"{pod['metadata']['name']}-{container}.log").write_text(log.stdout + log.stderr)
            events = kube(config, "get", "events", "-n", config["namespace"], "-o", "json")
            atomic_json(evidence / "events.json", json.loads(events.stdout))
        else:
            log = run(["podman", "logs", name], check=False)
            (evidence / "container.log").write_text(log.stdout + log.stderr)
        result["source"] = spec["source"]
        result["image"] = spec["image"]
        result["retained_at"] = time.time()
        result["files"] = inventory(directory / "results")
        # This receipt is the only authorization cleanup uses. It is published
        # after all runtime evidence and content hashes are on durable storage.
        atomic_json(directory / "retained.json", result)
        return result
