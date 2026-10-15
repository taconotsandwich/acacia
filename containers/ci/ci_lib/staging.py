import json
from pathlib import Path
import re
import shutil
import time

from .common import Error, apply, atomic_json, identity, kube, lock, read_json, run, safe_name, sha256
from . import executor, lifecycle, spec as specifications
from .infrastructure import LABEL


def approved_image(receipt, variant):
    if receipt.get("complete") is not True or receipt.get("platform") != "linux/amd64":
        raise Error("staging requires a complete published linux/amd64 image receipt")
    if not re.fullmatch(r"[a-f0-9]{40}", receipt.get("revision", "")):
        raise Error("published receipt lacks a source revision")
    images = [item for item in receipt.get("images", []) if item.get("variant") == variant]
    if len(images) != 1 or images[0].get("passed") is not True:
        raise Error("select exactly one passing image variant from the receipt")
    image = images[0]
    if not re.fullmatch(r"[^\s@]+@sha256:[a-f0-9]{64}", image.get("reference", "")):
        raise Error("staging requires an immutable registry image reference")
    if not re.fullmatch(r"sha256:[a-f0-9]{64}", image.get("image_id", "")):
        raise Error("published receipt lacks the tested image identity")
    return image


def create(config, receipt_path, variant, root, worker_image):
    receipt = read_json(receipt_path)
    image = approved_image(receipt, variant)
    name = identity("stage")
    directory = Path(config["state"]) / "stages" / name
    with lock(Path(config["state"]) / ".admission.lock"):
        if not lifecycle.available(config, {"id": name, "cpus": 1, "memory_mib": 512}):
            raise Error("no staging resource budget is available; finish or cancel an active run")
        directory.mkdir(parents=True)
        atomic_json(directory / "published.json", receipt)
        stage = {"id": name, "owner": config["owner"], "image": image,
                 "receipt_sha256": sha256(directory / "published.json"), "root": str(Path(root).resolve()),
                 "revision": run(["git", "-C", root, "rev-parse", "HEAD"]).stdout.strip(),
                 "worker_image": worker_image, "test_run": identity(), "phase": "created"}
        atomic_json(directory / "stage.json", stage)
    return resume(config, name)


def resume(config, name):
    directory = Path(config["state"]) / "stages" / safe_name(name)
    with lock(directory / ".stage.lock"):
        stage = read_json(directory / "stage.json")
        if stage["owner"] != config["owner"]:
            raise Error("staging ownership mismatch")
        if stage["phase"] == "cleaned":
            return read_json(directory / "result.json")
        if stage["phase"] == "verified":
            if (Path(config["state"]) / "runs" / stage["test_run"] / "retained.json").exists():
                lifecycle.cleanup(config, stage["test_run"])
            cleanup(config, stage, directory)
            return read_json(directory / "result.json")
        if (directory / "cancelled.json").exists():
            raise Error("staging cancellation is pending; complete it with stage-cancel")
        namespace = {"apiVersion": "v1", "kind": "Namespace", "metadata": {
            "name": name, "labels": {LABEL: config["owner"]}}}
        apply(config, namespace)
        apply(config, {"apiVersion": "v1", "kind": "ResourceQuota", "metadata": {
            "name": "staging", "namespace": name}, "spec": {"hard": {
                "limits.cpu": "1", "limits.memory": "512Mi", "pods": "1"}}})
        deployment_path = directory / "deployment.json"
        if deployment_path.exists():
            deployment = read_json(deployment_path)
            service = read_json(directory / "service.json")
        else:
            base = Path(__file__).resolve().parents[2] / "kubernetes/base"
            deployment = json.loads(kube(config, "create", "--dry-run=client", "--validate=false",
                                         "-f", base / "deployment.yaml", "-o", "json").stdout)
            service = json.loads(kube(config, "create", "--dry-run=client", "--validate=false",
                                      "-f", base / "service.yaml", "-o", "json").stdout)
            for obj in (deployment, service):
                obj["metadata"]["namespace"] = name
                obj["metadata"].setdefault("labels", {})[LABEL] = config["owner"]
            container = deployment["spec"]["template"]["spec"]["containers"][0]
            container["image"] = stage["image"]["reference"]
            container["imagePullPolicy"] = "IfNotPresent"
            # One replica is intentional for the match server topology. A
            # recreate strategy also avoids a second Pod exceeding its quota.
            deployment["spec"]["strategy"] = {"type": "Recreate"}
            service["spec"]["type"] = "ClusterIP"
            for port in service["spec"]["ports"]:
                port.pop("nodePort", None)
            atomic_json(deployment_path, deployment)
            atomic_json(directory / "service.json", service)
        apply(config, deployment)
        apply(config, service)
        stage["phase"] = "deployed"
        atomic_json(directory / "stage.json", stage)
        deadline = time.monotonic() + 180
        pod = None
        while time.monotonic() < deadline:
            if (directory / "cancelled.json").exists():
                raise Error("staging cancellation requested")
            pods = json.loads(kube(config, "get", "pods", "-n", name, "-o", "json").stdout)["items"]
            pod = next((p for p in pods if p.get("status", {}).get("podIP") and
                        (p.get("status", {}).get("containerStatuses") or [{}])[0].get("state", {}).get("running")), None)
            if pod:
                break
            time.sleep(1)
        if not pod:
            atomic_json(directory / "startup-failure.json", {"pods": pods})
            raise Error(f"staging server did not start; evidence retained at {directory}")
        actual = pod["status"]["containerStatuses"][0].get("imageID", "")
        accepted = (stage["image"]["reference"].split("@")[-1], stage["image"]["image_id"])
        if not any(actual.endswith(digest) for digest in accepted):
            raise Error(f"staging runtime image does not match its receipt: {actual}")
        atomic_json(directory / "running-pod.json", pod)
        test_dir = Path(config["state"]) / "runs" / stage["test_run"]
        if not (test_dir / "input/spec.json").exists():
            if test_dir.exists():
                shutil.rmtree(test_dir)
            command = ["just", "--tempdir", "/tmp", "--justfile", "/input/recipes/mod.just", "_stage-probe", f"http://{pod['status']['podIP']}:8080",
                       f"http://acacia-server.{name}.svc.cluster.local:8080"]
            specifications.create(stage["root"], test_dir.parent, stage["worker_image"],
                                  revision=stage["revision"], name=stage["test_run"], cpus=1,
                                  memory_mib=1024, deadline=300, command=command)
        if (directory / "cancelled.json").exists():
            raise Error("staging cancellation requested")
        if not (test_dir / "retained.json").exists():
            executor.launch(config, stage["test_run"])
        outcome = lifecycle.wait(config, stage["test_run"], timeout=600)
        if outcome["outcome"] == "passed":
            kube(config, "rollout", "status", "deployment/acacia-server", "-n", name, "--timeout=60s")
        log = kube(config, "logs", "deployment/acacia-server", "-n", name, check=False)
        (directory / "server.log").write_text(log.stdout + log.stderr)
        atomic_json(directory / "resources.json", json.loads(kube(config, "get", "pods,services,deployments",
                                                                  "-n", name, "-o", "json").stdout))
        result = {"id": name, "outcome": outcome["outcome"], "image": stage["image"],
                  "receipt_sha256": stage["receipt_sha256"], "test_run": stage["test_run"],
                  "actual_image": actual, "completed_at": time.time()}
        atomic_json(directory / "result.json", result)
        stage["phase"] = "verified"
        atomic_json(directory / "stage.json", stage)
        lifecycle.cleanup(config, stage["test_run"])
        cleanup(config, stage, directory)
        return result


def cleanup(config, stage, directory):
    response = kube(config, "get", "namespace", stage["id"], "-o", "json", "--ignore-not-found")
    if response.stdout.strip():
        obj = json.loads(response.stdout)
        if obj["metadata"].get("labels", {}).get(LABEL) != config["owner"]:
            raise Error("refusing to delete an unrelated staging namespace")
        kube(config, "delete", "namespace", stage["id"], "--wait=true", "--timeout=90s")
    stage["phase"] = "cleaned"
    atomic_json(directory / "stage.json", stage)


def cancel(config, name):
    directory = Path(config["state"]) / "stages" / safe_name(name)
    stage = read_json(directory / "stage.json")
    if stage["owner"] != config["owner"]:
        raise Error("staging ownership mismatch")
    if stage["phase"] != "cleaned":
        atomic_json(directory / "cancelled.json", {"requested_at": time.time()})
        test_dir = Path(config["state"]) / "runs" / stage["test_run"]
        if (test_dir / "input/spec.json").exists():
            lifecycle.cancel(config, stage["test_run"])
    with lock(directory / ".stage.lock"):
        stage = read_json(directory / "stage.json")
        if stage["owner"] != config["owner"]:
            raise Error("staging ownership mismatch")
        if stage["phase"] == "cleaned":
            return read_json(directory / "result.json")
        test_dir = Path(config["state"]) / "runs" / stage["test_run"]
        if (test_dir / "input/spec.json").exists():
            lifecycle.cancel(config, stage["test_run"])
            lifecycle.wait(config, stage["test_run"], timeout=120)
            lifecycle.cleanup(config, stage["test_run"])
        namespace = kube(config, "get", "namespace", name, "-o", "json", "--ignore-not-found")
        if namespace.stdout.strip():
            obj = json.loads(namespace.stdout)
            if obj["metadata"].get("labels", {}).get(LABEL) != config["owner"]:
                raise Error("refusing to cancel an unrelated namespace")
            resources = kube(config, "get", "pods,services,deployments", "-n", name, "-o", "json")
            atomic_json(directory / "resources.json", json.loads(resources.stdout))
            log = kube(config, "logs", "deployment/acacia-server", "-n", name, check=False)
            (directory / "server.log").write_text(log.stdout + log.stderr)
        result = {"id": name, "outcome": "cancelled", "image": stage["image"],
                  "receipt_sha256": stage["receipt_sha256"], "test_run": stage["test_run"]}
        atomic_json(directory / "result.json", result)
        stage["phase"] = "verified"
        atomic_json(directory / "stage.json", stage)
        cleanup(config, stage, directory)
        return result
