set positional-arguments

default:
    @just --list

actions *args:
    @cargo run --quiet -p acacia-dev -- actions {{args}}

actions-json:
    @cargo run --quiet -p acacia-dev -- actions --json

actions-coverage:
    @cargo run --quiet -p acacia-dev -- actions --coverage

check *args:
    @cargo run --quiet -p acacia-dev -- check "$@"

plan *args:
    @cargo run --quiet -p acacia-dev -- plan "$@"

tiers:
    @cargo run --quiet -p acacia-dev -- tiers

inspect *args:
    @cargo run --quiet -p acacia-dev -- inspect "$@"

line-cap:
    @cargo run --quiet -p acacia-dev -- line-cap

unsafe-budget:
    @cargo run --quiet -p acacia-dev -- unsafe-budget

miri:
    @cargo run --quiet -p acacia-dev -- miri

complexity:
    @cargo run --quiet -p acacia-dev -- complexity


warnings *args:
    @cargo run --quiet -p acacia-dev -- warnings {{args}}

machete *args:
    @cargo run --quiet -p acacia-dev -- machete {{args}}

deny *args:
    @cargo run --quiet -p acacia-dev -- deny {{args}}

toolchain-check:
    @cargo run --quiet -p acacia-dev -- toolchain-check

nativeaot-link:
    @cargo run --quiet -p acacia-dev -- nativeaot-link

_mutants-guard:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! cargo mutants --version >/dev/null 2>&1; then
        printf '%s\n' 'cargo-mutants is not installed; run "cargo install --locked cargo-mutants@27.1.0"'
        exit 1
    fi

mutants-render: _mutants-guard
    #!/usr/bin/env bash
    set -euo pipefail
    cargo mutants --package acacia-render \
        --file crates/acacia-render/src/config/merge.rs \
        --file crates/acacia-render/src/config/registry.rs \
        --output target/mutants \
        --no-shuffle \
        --config mutants.toml

mutants-diff base="main": _mutants-guard
    #!/usr/bin/env bash
    set -euo pipefail
    merge_base="$(git merge-base HEAD "{{base}}")"
    diff_file="$(mktemp)"
    trap 'rm -f "$diff_file"' EXIT
    git diff "$merge_base" -- > "$diff_file"
    if [[ ! -s "$diff_file" ]]; then
        printf '%s\n' 'No changes to test.'
        exit 0
    fi
    cargo mutants --in-diff "$diff_file" --output target/mutants --config mutants.toml

# Manual/overnight only.
mutants-sweep: _mutants-guard
    #!/usr/bin/env bash
    set -euo pipefail
    cargo mutants --output target/mutants --config mutants.toml

bench *args:
    @cargo run --quiet -p acacia-dev -- bench "$@"

bench-list *args:
    @cargo run --quiet -p acacia-dev -- bench-list "$@"

bench-check:
    @cargo run --quiet -p acacia-dev -- bench-check

bundle *args:
    @cargo run --quiet -p acacia-dev -- bundle "$@"

check-bindgen:
    @cargo run --quiet -p acacia-dev -- check-bindgen

coverage *args:
    @cargo run --quiet -p acacia-dev -- coverage {{args}}

editor-build-plan profile="full" format="json" *args:
    @cargo run --quiet -p acacia-dev -- editor-build-plan --engine-profile "{{profile}}" --format "{{format}}" {{args}}

editor-build-plan-shell profile="full" *args:
    @cargo run --quiet -p acacia-dev -- editor-build-plan --engine-profile "{{profile}}" --format shell {{args}}

engine-package-report *args:
    @cargo run --quiet -p acacia-dev -- engine-package-report {{args}}

engine-package-report-json:
    @cargo run --quiet -p acacia-dev -- engine-package-report --json

engine-package-sync *args:
    @cargo run --quiet -p acacia-dev -- engine-package-sync {{args}}

engine-package-sync-check:
    @cargo run --quiet -p acacia-dev -- engine-package-sync --check

engine-package-sync-write:
    @cargo run --quiet -p acacia-dev -- engine-package-sync --write

k8s-conformance *args:
    @containers/kubernetes/conformance {{args}}
