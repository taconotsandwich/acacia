deny *args:
    @env -u CARGO_PKG_NAME cargo deny check "$@"

machete:
    @env -u CARGO_PKG_NAME cargo machete ./Cargo.toml crates samples

lockfiles:
    #!/bin/bash
    set -uo pipefail
    status=0
    checked=0
    while IFS= read -r -d '' lock; do
        checked=$((checked + 1))
        manifest=${lock%Cargo.lock}Cargo.toml
        if output=$(cargo update --workspace --locked --offline --quiet \
            --manifest-path "$manifest" 2>&1); then
            echo "lockfile current: $lock"
        else
            echo "lockfile stale: $lock" >&2
            printf '%s\n' "$output" | sed 's/^/    /' >&2
            status=1
        fi
    done < <(git ls-files -z -- '*Cargo.lock')
    if [ "$checked" -eq 0 ]; then
        echo "lockfiles: git listed no committed Cargo.lock" >&2
        exit 1
    fi
    exit "$status"

lockfile-changes base="HEAD" revision="":
    @uv run --offline --no-cache --no-project python -I {{ quote(justfile_directory() / ".config/just/lockfile-changes.py") }} {{ quote(base) }} {{ quote(revision) }}

k8s:
    @containers/kubernetes/conformance
