import argparse
import json
import os
from pathlib import Path
import subprocess
import shlex
import sys

from .common import Error, config_at, read_json
from . import executor, results, lifecycle, staging, acceptance, benchmark, scheduler
from . import infrastructure


def parser():
    cli = argparse.ArgumentParser(description="Local Acacia CI: isolated workers and retained results")
    cli.add_argument("--state", default=os.environ.get("ACACIA_CI_STATE", str(
        Path(os.environ.get("XDG_STATE_HOME", Path.home() / ".local/state")) / "acacia-ci")))
    commands = cli.add_subparsers(dest="action", required=True)
    up = commands.add_parser("up", help="create/reconcile infrastructure; retain existing data")
    up.add_argument("--cluster", default="acacia-ci")
    up.add_argument("--registry-port", type=int, default=5055)
    up.add_argument("--cpus", type=int, default=4)
    up.add_argument("--memory-mib", type=int, default=8192)
    up.add_argument("--max-runs", type=int, default=2)
    up.add_argument("--node-image", default=infrastructure.NODE)
    commands.add_parser("down", help="remove idle cluster nodes while preserving state")
    image = commands.add_parser("image", help="publish an existing Podman worker image by digest")
    image.add_argument("image")
    commands.add_parser("cache-env", help="print shared-cache environment for containers/fedora/run")
    submit = commands.add_parser("submit", help="capture source and submit an independent verification run")
    submit.add_argument("--root", default=".")
    submit.add_argument("--image", help="immutable worker reference; defaults to the published worker")
    submit.add_argument("--backend", choices=("kubernetes", "podman"), default="kubernetes")
    submit.add_argument("--source", choices=("commit", "worktree"), default="commit")
    submit.add_argument("--revision", default="HEAD")
    submit.add_argument("--tier", action="append", dest="tiers")
    submit.add_argument("--only", action="append")
    submit.add_argument("--cpus", type=int, default=2)
    submit.add_argument("--memory-mib", type=int, default=4096)
    submit.add_argument("--disk-mib", type=int, default=16384)
    submit.add_argument("--jobs", type=int, default=1)
    submit.add_argument("--deadline", type=int, default=1800)
    submit.add_argument("--artifact", action="append", default=[])
    submit.add_argument("--iterations", type=int, default=1)
    submit.add_argument("--cache-prefix", default="acacia-ci")
    submit.add_argument("--command", nargs=argparse.REMAINDER,
                        help="explicit workload argv instead of just check (no shell interpolation)")
    for action in ("status", "collect", "resume", "cancel", "cleanup", "wait", "logs"):
        command = commands.add_parser(action, help=f"{action} a recorded run")
        command.add_argument("run")
        if action in ("wait", "logs"):
            command.add_argument("--follow", action="store_true")
            command.add_argument("--timeout", type=int, default=0)
    stage = commands.add_parser("stage", help="deploy and verify an approved published image receipt")
    stage.add_argument("receipt")
    stage.add_argument("--variant", required=True)
    stage.add_argument("--root", default=".")
    resume = commands.add_parser("stage-resume", help="reconnect to an interrupted staging verification")
    resume.add_argument("stage")
    cancel = commands.add_parser("stage-cancel", help="retain evidence and remove interrupted staging resources")
    cancel.add_argument("stage")
    verify = commands.add_parser("verify", help="exercise real worker isolation, failures and cleanup")
    verify.add_argument("--recreate", action="store_true", help="also recreate idle cluster nodes to check storage survival")
    bench = commands.add_parser("benchmark", help="compare both executors using one captured source and workload")
    bench.add_argument("run")
    commands.add_parser("drain", help="reconcile the queue until all submitted runs finish")
    return cli


def main():
    args = parser().parse_args()
    try:
        if args.action == "up":
            value = infrastructure.up(args.state, cluster=args.cluster, registry_port=args.registry_port,
                                      cpus=args.cpus, memory_mib=args.memory_mib,
                                      max_runs=args.max_runs, node_image=args.node_image)
            scheduler.ensure(value)
        else:
            config = config_at(args.state)
            if args.action == "drain":
                scheduler.drain(config)
                value = {"queue": "reconciled"}
            elif args.action == "verify":
                image = read_json(Path(config["state"]) / "worker-image.json")["reference"]
                value = acceptance.verify(config, image, args.recreate)
            elif args.action == "benchmark":
                value = benchmark.compare(config, args.run)
                print(json.dumps(value, indent=2))
                return 0 if value["complete"] else 1
            elif args.action in ("stage", "stage-resume", "stage-cancel"):
                if args.action == "stage":
                    image = read_json(Path(config["state"]) / "worker-image.json")["reference"]
                    value = staging.create(config, args.receipt, args.variant, args.root, image)
                elif args.action == "stage-cancel":
                    value = staging.cancel(config, args.stage)
                else:
                    value = staging.resume(config, args.stage)
                print(json.dumps(value, indent=2))
                return 0 if value["outcome"] == "passed" or args.action == "stage-cancel" else 1
            elif args.action == "resume":
                executor.launch(config, args.run)
                scheduler.ensure(config)
                value = results.observe(config, args.run)
            elif args.action == "cancel":
                value = lifecycle.cancel(config, args.run)
            elif args.action == "cleanup":
                value = lifecycle.cleanup(config, args.run)
            elif args.action == "wait" or (args.action == "logs" and args.follow):
                value = lifecycle.wait(config, args.run, args.timeout, args.follow)
                print(json.dumps(value, indent=2))
                return 0 if value["outcome"] == "passed" else 1
            elif args.action == "logs":
                from .common import run_at
                lifecycle.logs(run_at(config, args.run), {})
                return 0
            elif args.action == "status":
                value = results.observe(config, args.run)
            elif args.action == "collect":
                value = results.collect(config, args.run)
            elif args.action == "submit":
                image = args.image or read_json(Path(config["state"]) / "worker-image.json")["reference"]
                value = executor.submit(config, args.root, image, backend=args.backend, mode=args.source,
                                        revision=args.revision, tiers=args.tiers, only=args.only,
                                        command=args.command, cpus=args.cpus, memory_mib=args.memory_mib,
                                        disk_mib=args.disk_mib, jobs=args.jobs, deadline=args.deadline,
                                        artifacts=args.artifact, iterations=args.iterations,
                                        cache_prefix=args.cache_prefix)
                scheduler.ensure(config)
            elif args.action == "down":
                value = infrastructure.down(config)
            elif args.action == "image":
                value = infrastructure.publish_worker(config, args.image)
            elif args.action == "cache-env":
                for key, value in {"SCCACHE_REDIS_ENDPOINT": config["podman_cache_endpoint"],
                                   "SCCACHE_REDIS_KEY_PREFIX": "acacia-ci",
                                   "ACACIA_CACHE_NETWORK": "kind"}.items():
                    print(f"export {key}={shlex.quote(value)}")
                return 0
        if isinstance(value, dict):
            value.pop("runtime", None)
        print(json.dumps(value, indent=2))
        return 0
    except (Error, OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"acacia-ci: {error}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        return 130
