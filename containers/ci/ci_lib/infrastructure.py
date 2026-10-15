import json
import os
from pathlib import Path
import re
import shutil
import time
import urllib.request
import uuid

from .common import Error, apply, atomic_json, kube, lock, read_json, run, safe_name

NODE = "docker.io/kindest/node@sha256:1aac8018c42eb5d48fae5be507caaee789fc6d9b9b3f560359dd4157ac00d4f6"
REGISTRY = "docker.io/library/registry@sha256:21078ecfcba8a0cd7e1a384f75b3509899661dd21823bf1da21b5a4674aaceb9"
REDIS = "docker.io/library/redis@sha256:858f009f9709ce576febc734aa78b8f6d624b82571f9ddb6bda4377c833b3499"
LABEL = "acacia.ci.owner"


def kind(config, *args):
    return run([config["kind"], *args], env={**os.environ, "KIND_EXPERIMENTAL_PROVIDER": "podman"})


def inspect(name):
    result = run(["podman", "container", "inspect", name], check=False)
    return json.loads(result.stdout)[0] if result.returncode == 0 else None


def service(config, suffix, image, mounts, extra=(), command=()):
    name = f"{config['cluster']}-{suffix}"
    current = inspect(name)
    if current:
        if current["Config"].get("Labels", {}).get(LABEL) != config["owner"]:
            raise Error(f"refusing to reuse another owner's container: {name}")
        run(["podman", "start", name])
    else:
        argv = ["podman", "run", "-d", "--name", name, "--network", "kind",
                "--restart", "unless-stopped", "--label", f"{LABEL}={config['owner']}",
                "--security-opt", "label=disable", "--cpus", "1", "--memory", "1g"]
        for source, target in mounts:
            Path(source).mkdir(parents=True, exist_ok=True)
            argv += ["--volume", f"{source}:{target}"]
        run([*argv, *extra, image, *command])
    return inspect(name)


def ensure_node_owned(config):
    node = inspect(f"{config['cluster']}-control-plane")
    if not node:
        return False
    mounts = node.get("Mounts", [])
    if not any(item.get("Destination") == "/acacia-ci" and
               Path(item.get("Source", "")).resolve() == Path(config["state"]) for item in mounts):
        raise Error("the existing cluster is not backed by this CI state directory")
    return True


def up(state, *, cluster="acacia-ci", registry_port=5055, cpus=4, memory_mib=8192,
       max_runs=2, node_image=NODE, kind_binary=None):
    state = Path(state).resolve()
    state.mkdir(parents=True, exist_ok=True)
    with lock(state / ".infrastructure.lock"):
        saved = state / "config.json"
        if saved.exists():
            config = read_json(saved)
        else:
            if cpus < 1 or memory_mib < 512 or max_runs < 1 or not 1024 <= registry_port <= 65535:
                raise Error("invalid cluster resource budget or registry port")
            binary = kind_binary or os.environ.get("ACACIA_KIND") or shutil.which("kind")
            if not binary:
                raise Error("kind is not installed; set ACACIA_KIND to its executable")
            config = {"schema": 1, "owner": uuid.uuid4().hex, "state": str(state),
                      "cluster": safe_name(cluster), "namespace": "acacia-ci",
                      "registry_port": registry_port, "cpus": cpus,
                      "memory_mib": memory_mib, "max_runs": max_runs,
                      "kind": str(Path(binary).resolve()), "node_image": node_image,
                      "kubeconfig": str(state / "kubeconfig")}
            atomic_json(saved, config)
        if not ensure_node_owned(config):
            spec = {"kind": "Cluster", "apiVersion": "kind.x-k8s.io/v1alpha4",
                    "nodes": [{"role": "control-plane", "image": config["node_image"],
                               "extraMounts": [{"hostPath": str(state), "containerPath": "/acacia-ci"}]}]}
            atomic_json(state / "kind.json", spec)
            kind(config, "create", "cluster", "--name", config["cluster"], "--config",
                 state / "kind.json", "--kubeconfig", config["kubeconfig"], "--wait", "180s")
        node_name = f"{config['cluster']}-control-plane"
        # Include control-plane headroom outside the worker namespace budget.
        run(["podman", "update", "--cpus", str(config["cpus"] + 2), "--memory",
             f"{config['memory_mib'] + 2048}m", node_name])
        service(config, "registry", REGISTRY, [(state / "registry", "/var/lib/registry")],
                ["--publish", f"127.0.0.1:{config['registry_port']}:5000"])
        cache = service(config, "cache", REDIS, [(state / "cache", "/data")], ["--user", "0"],
                        ["redis-server", "--appendonly", "yes", "--maxmemory", "512mb",
                         "--maxmemory-policy", "allkeys-lru"])
        ip = cache["NetworkSettings"]["Networks"]["kind"]["IPAddress"]
        config["cache_endpoint"] = f"redis://{ip}:6379"
        config["podman_cache_endpoint"] = f"redis://{config['cluster']}-cache:6379"
        registry = f"localhost:{config['registry_port']}"
        directory = f"/etc/containerd/certs.d/{registry}"
        run(["podman", "exec", node_name, "mkdir", "-p", directory])
        hosts = f'[host."http://{config["cluster"]}-registry:5000"]\n  capabilities = ["pull", "resolve"]\n'
        run(["podman", "exec", "-i", node_name, "cp", "/dev/stdin", f"{directory}/hosts.toml"], input=hosts)
        apply(config, {"apiVersion": "v1", "kind": "Namespace", "metadata": {
            "name": config["namespace"], "labels": {LABEL: config["owner"]}}})
        apply(config, {"apiVersion": "v1", "kind": "ResourceQuota", "metadata": {
            "name": "workers", "namespace": config["namespace"]}, "spec": {"hard": {
                "requests.cpu": str(config["cpus"]), "limits.cpu": str(config["cpus"]),
                "requests.memory": f"{config['memory_mib']}Mi",
                "limits.memory": f"{config['memory_mib']}Mi", "pods": str(config["max_runs"])}}})
        run(["podman", "exec", f"{config['cluster']}-cache", "redis-cli", "ping"])
        deadline = time.monotonic() + 30
        while True:
            try:
                with urllib.request.urlopen(f"http://{registry}/v2/", timeout=2):
                    break
            except OSError:
                if time.monotonic() > deadline:
                    raise Error("local registry did not become ready")
                time.sleep(0.25)
        atomic_json(saved, config)
        return config


def down(config):
    with lock(Path(config["state"]) / ".infrastructure.lock"), lock(Path(config["state"]) / ".admission.lock"):
        from .results import observe, collect
        from .lifecycle import cleanup
        for path in (Path(config["state"]) / "runs").glob("*/input/spec.json"):
            name = read_json(path)["id"]
            if not observe(config, name)["terminal"]:
                raise Error("finish or cancel queued and active runs before deleting the CI cluster")
            if not (path.parent.parent / "cleaned.json").exists():
                collect(config, name)
                cleanup(config, name)
        for path in (Path(config["state"]) / "stages").glob("*/stage.json"):
            if read_json(path)["phase"] != "cleaned":
                raise Error("finish or cancel staging verification before deleting the CI cluster")
        if ensure_node_owned(config):
            active = kube(config, "get", "pods", "-n", config["namespace"], "-o", "json")
            if any(p.get("status", {}).get("phase") not in ("Succeeded", "Failed")
                   for p in json.loads(active.stdout)["items"]):
                raise Error("cancel or finish active runs before deleting the CI cluster")
            (Path(config["state"]) / ".coordinator-stop").touch()
            kind(config, "delete", "cluster", "--name", config["cluster"],
                 "--kubeconfig", config["kubeconfig"])
        # Host-backed registry, cache and results intentionally outlive nodes.


def publish_worker(config, image):
    info = json.loads(run(["podman", "image", "inspect", image]).stdout)[0]
    image_id = info["Id"].removeprefix("sha256:")
    if info["Os"] != "linux" or info["Architecture"] != "amd64":
        raise Error("local CI currently requires a Linux amd64 worker image")
    repository = f"localhost:{config['registry_port']}/acacia-worker"
    destination = f"{repository}:{image_id}"
    digest_file = Path(config["state"]) / f"push-{uuid.uuid4().hex}.digest"
    try:
        run(["podman", "push", "--tls-verify=false", "--digestfile", digest_file, image_id,
             f"docker://{destination}"])
        digest = digest_file.read_text().strip()
        if not re.fullmatch(r"sha256:[a-f0-9]{64}", digest):
            raise Error("registry did not return an immutable image digest")
        reference = f"{repository}@{digest}"
        run(["podman", "pull", "--tls-verify=false", reference])
        actual = json.loads(run(["podman", "image", "inspect", reference]).stdout)[0]["Id"]
        if actual.removeprefix("sha256:") != image_id:
            raise Error("published worker image differs from the selected image")
        atomic_json(Path(config["state"]) / "worker-image.json",
                    {"image_id": f"sha256:{image_id}", "reference": reference})
        return reference
    finally:
        digest_file.unlink(missing_ok=True)
