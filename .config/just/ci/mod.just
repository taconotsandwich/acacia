set positional-arguments
set no-cd

export ACACIA_CI_RECIPES := module_directory()

# List local CI commands. ACACIA_CI_STATE selects the persistent state directory.
[default]
[group("validation")]
help:
    @just --justfile {{ quote(module_file()) }} --list

import "worker.just"
import "supervision.just"
import "liveness-tests.just"
import "liveness-acceptance.just"
import "source.just"
import "source-tests.just"
import "infrastructure.just"
import "gpu.just"
import "android.just"
import "android-tests.just"
import "executor.just"
import "launch.just"
import "launch-tests.just"
import "results.just"
import "evidence.just"
import "evidence-tests.just"
import "runtime.just"
import "host.just"
import "controller-tests.just"
import "controller-acceptance.just"
import "orphan-tests.just"
import "runtime-tests.just"
import "staging.just"
import "staging-prepare.just"
import "staging-tests.just"
import "staging-recovery-tests.just"
import "benchmark.just"
import "tests.just"
import "catalog-tests.just"
import "state-tests.just"
import "acceptance.just"

import "ui.just"

# Check the Kubernetes lifecycle on the configured Linux host.
[group("infrastructure")]
[working-directory: module_directory() / "../../.."]
k8s:
    @containers/kubernetes/conformance
