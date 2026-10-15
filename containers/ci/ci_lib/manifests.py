from .infrastructure import LABEL


def job(config, spec):
    name = spec["id"]
    labels = {LABEL: config["owner"], "acacia.ci.run": name}
    resources = {"cpu": str(spec["cpus"]), "memory": f"{spec['memory_mib']}Mi",
                 "ephemeral-storage": f"{spec['disk_mib']}Mi"}
    mounts = [{"name": name, "mountPath": path, **({"readOnly": True} if name == "input" else {})}
              for name, path in (("input", "/input"), ("results", "/results"),
                                 ("workspace", "/workspace"), ("home", "/root"),
                                 ("runtime", "/run"), ("tmp", "/tmp"), ("vartmp", "/var/tmp"))]
    env = {"RUSTC_WRAPPER": "sccache", "SCCACHE_IDLE_TIMEOUT": "0",
           "SCCACHE_REDIS_ENDPOINT": config["cache_endpoint"],
           "SCCACHE_REDIS_KEY_PREFIX": spec["cache_prefix"],
           "CARGO_INCREMENTAL": "0", "CARGO_BUILD_JOBS": str(max(1, spec["cpus"] // spec["jobs"])),
           "RUST_TEST_THREADS": "1", "NEXTEST_TEST_THREADS": "1"}
    worker = {"name": "worker", "image": spec["image"], "imagePullPolicy": "IfNotPresent",
              "command": ["bash", "/input/bootstrap", "just", "--tempdir", "/tmp", "--justfile", "/input/recipes/mod.just", "_worker"],
              "workingDir": "/input", "volumeMounts": mounts,
              "env": [{"name": key, "value": value} for key, value in env.items()] + [
                  {"name": "ACACIA_ATTEMPT", "valueFrom": {"fieldRef": {"fieldPath": "metadata.uid"}}}],
              "resources": {"requests": resources, "limits": resources},
              "securityContext": {"readOnlyRootFilesystem": True, "allowPrivilegeEscalation": False}}
    volumes = [{"name": part, "hostPath": {"path": f"/acacia-ci/runs/{name}/{part}", "type": "Directory"}}
               for part in ("input", "results")]
    volumes += [{"name": part, "emptyDir": {"sizeLimit": f"{spec['disk_mib']}Mi"}}
                for part in ("workspace", "home", "runtime", "tmp", "vartmp")]
    seed = {"name": "seed-home", "image": spec["image"], "imagePullPolicy": "IfNotPresent",
            "command": ["sh", "-c", "cp -a /root/. /worker-home/"],
            "volumeMounts": [{"name": "home", "mountPath": "/worker-home"}],
            "resources": {"requests": resources, "limits": resources},
            "securityContext": {"readOnlyRootFilesystem": True, "allowPrivilegeEscalation": False}}
    return {"apiVersion": "batch/v1", "kind": "Job", "metadata": {
        "name": name, "namespace": config["namespace"], "labels": labels}, "spec": {
        "backoffLimit": 0, "activeDeadlineSeconds": spec["deadline"] + 60,
        # TTL is assigned only by cleanup, after host-side result retention.
        "template": {"metadata": {"labels": labels}, "spec": {
            "restartPolicy": "Never", "automountServiceAccountToken": False,
            "terminationGracePeriodSeconds": 30, "nodeSelector": {"kubernetes.io/arch": "amd64"},
            "initContainers": [seed], "containers": [worker], "volumes": volumes}}}}
