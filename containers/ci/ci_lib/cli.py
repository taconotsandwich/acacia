import argparse
import json
import os
from pathlib import Path
import subprocess
import shlex
import sys

from .common import Error, config_at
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
    return cli


def main():
    args = parser().parse_args()
    try:
        if args.action == "up":
            value = infrastructure.up(args.state, cluster=args.cluster, registry_port=args.registry_port,
                                      cpus=args.cpus, memory_mib=args.memory_mib,
                                      max_runs=args.max_runs, node_image=args.node_image)
        else:
            config = config_at(args.state)
            if args.action == "down":
                value = infrastructure.down(config)
            elif args.action == "image":
                value = infrastructure.publish_worker(config, args.image)
            elif args.action == "cache-env":
                for key, value in {"SCCACHE_REDIS_ENDPOINT": config["podman_cache_endpoint"],
                                   "SCCACHE_REDIS_KEY_PREFIX": "acacia-ci",
                                   "ACACIA_CACHE_NETWORK": "kind"}.items():
                    print(f"export {key}={shlex.quote(value)}")
                return 0
        print(json.dumps(value, indent=2))
        return 0
    except (Error, OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"acacia-ci: {error}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        return 130
