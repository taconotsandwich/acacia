set positional-arguments

# List tasks and where to find their usage.
[group('discovery')]
default:
    @just --list
    @printf '\nTasks use defaults when no arguments are supplied.\nDetails: just --usage <task>\nCheck tiers: just tiers\nBundle commands: just bundle --help\n'

# List actions; --coverage adds coverage metadata, --json changes the output.
[group('discovery')]
actions *args:
    @cargo run --quiet -p acacia-dev -- actions "$@"

# Run fast checks by default; choose a tier from `just tiers`, or use --help.
[group('checks')]
check *args:
    @cargo run --quiet -p acacia-dev -- check "$@"

# Preview fast checks by default; accepts the same tier and filters as check.
[group('checks')]
plan *args:
    @cargo run --quiet -p acacia-dev -- plan "$@"

# List check tiers, their purposes, and step counts.
[group('discovery')]
tiers:
    @cargo run --quiet -p acacia-dev -- tiers

# Inspect all canonical samples by default; --help lists sample selectors.
[group('checks')]
inspect *args:
    @cargo run --quiet -p acacia-dev -- inspect "$@"

# Check the 640-line source limit and recorded exceptions.
[group('checks')]
line-cap:
    @cargo run --quiet -p acacia-dev -- line-cap

# Check function complexity against the workspace ceiling.
[group('checks')]
complexity:
    @cargo run --quiet -p acacia-dev -- complexity

# Run the workspace Clippy warnings gate.
[group('checks')]
warnings:
    @cargo run --quiet -p acacia-dev -- warnings

# Check for unused Cargo dependencies.
[group('checks')]
machete:
    @cargo run --quiet -p acacia-dev -- machete

# Check dependency policy; optional arguments go to `cargo deny check`.
[group('checks')]
deny *args:
    @cargo run --quiet -p acacia-dev -- deny "$@"

# Verify active Rust and .NET toolchains match repository pins.
[group('checks')]
toolchain-check:
    @cargo run --quiet -p acacia-dev -- toolchain-check

# Compile and link the managed engine through NativeAOT.
[group('checks')]
nativeaot-link:
    @cargo run --quiet -p acacia-dev -- nativeaot-link

_mutants-guard:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! cargo mutants --version >/dev/null 2>&1; then
        printf '%s\n' 'cargo-mutants is not installed; run "cargo install --locked cargo-mutants@27.1.0"'
        exit 1
    fi

# Mutation-test render configuration merge and registry code.
[group('mutation')]
mutants-render: _mutants-guard
    #!/usr/bin/env bash
    set -euo pipefail
    cargo mutants --package acacia-render \
        --file crates/acacia-render/src/config/merge.rs \
        --file crates/acacia-render/src/config/registry.rs \
        --output target/mutants \
        --no-shuffle \
        --config mutants.toml

# Mutation-test changes since the merge base; defaults to main.
[group('mutation')]
mutants-diff base="main": _mutants-guard
    #!/usr/bin/env bash
    set -euo pipefail
    merge_base="$(git merge-base HEAD "$1")"
    diff_file="$(mktemp)"
    trap 'rm -f "$diff_file"' EXIT
    git diff "$merge_base" -- > "$diff_file"
    if [[ ! -s "$diff_file" ]]; then
        printf '%s\n' 'No changes to test.'
        exit 0
    fi
    cargo mutants --in-diff "$diff_file" --output target/mutants --config mutants.toml

# Run the full mutation sweep; manual/overnight only.
[group('mutation')]
mutants-sweep: _mutants-guard
    #!/usr/bin/env bash
    set -euo pipefail
    cargo mutants --output target/mutants --config mutants.toml

# Run all benchmark sets by default; --help lists sets and baseline options.
[group('benchmarks')]
bench *args:
    @cargo run --quiet -p acacia-dev -- bench "$@"

# List all benchmark cases by default; optionally select one set.
[group('benchmarks')]
bench-list *args:
    @cargo run --quiet -p acacia-dev -- bench-list "$@"

# Validate the benchmark registry without running benchmarks.
[group('benchmarks')]
bench-check:
    @cargo run --quiet -p acacia-dev -- bench-check

# Build the full development bundle; --help lists build/install/use/list/uninstall.
[group('bundles')]
bundle *args:
    @cargo run --quiet -p acacia-dev -- bundle "$@"

# Regenerate bindings temporarily and check for committed-output drift.
[group('checks')]
check-bindgen:
    @cargo run --quiet -p acacia-dev -- check-bindgen

# Collect Rust and C# coverage by default; --help lists scope and report options.
[group('checks')]
coverage *args:
    @cargo run --quiet -p acacia-dev -- coverage "$@"

# Print the full editor build plan as JSON; --help lists profile and output options.
[group('packages')]
editor-build-plan *args:
    @cargo run --quiet -p acacia-dev -- editor-build-plan "$@"

# Check engine package compile contracts; --json changes the output.
[group('packages')]
engine-package-report *args:
    @cargo run --quiet -p acacia-dev -- engine-package-report "$@"

# Check generated Cargo features by default; --write updates them, --json changes output.
[group('packages')]
engine-package-sync *args:
    @cargo run --quiet -p acacia-dev -- engine-package-sync "$@"

# Check dedicated-server Kubernetes lifecycle on a Linux x86_64 host.
[group('checks')]
k8s-conformance:
    @containers/kubernetes/conformance
