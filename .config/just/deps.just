# Check deny, copyleft, unused and lockfiles; changes reports lock moves with --base and --revision.
[group("quality")]
deps *args:
    #!/bin/sh
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} deps "$0" "$@"; done
    scope=${1-all}
    if [ "$#" -gt 0 ]; then shift; fi
    base=HEAD
    revision=
    if [ "$scope" = changes ]; then
        while [ "$#" -gt 0 ]; do
            case "$1" in
            --base) base=${2:?--base requires a revision}; shift 2 ;;
            --revision) revision=${2:?--revision requires a revision}; shift 2 ;;
            *) echo "unknown changes option: $1" >&2; exit 2 ;;
            esac
        done
    fi
    case "$scope" in
    deny) exec env -u CARGO_PKG_NAME cargo deny --locked check "$@" ;;
    all|copyleft|unused|lockfiles|changes) ;;
    *) echo 'usage: just deps [deny|copyleft|unused|lockfiles|changes --base REF --revision REF]' >&2; exit 2 ;;
    esac
    [ "$#" -eq 0 ] || { echo "unexpected argument: $1" >&2; exit 2; }
    case "$scope" in
    all)
        just deps deny
        just deps copyleft
        just deps unused
        just deps lockfiles ;;
    copyleft) exec just _deps-copyleft ;;
    unused) exec env -u CARGO_PKG_NAME cargo machete ./Cargo.toml crates samples ;;
    lockfiles) exec just _deps-lockfiles ;;
    changes) exec uv run --offline --no-cache --no-project python -I {{ quote(justfile_directory() / ".config/just/lockfile-changes.py") }} "$base" "$revision" ;;
    esac

[private]
_deps-copyleft:
    #!/bin/sh
    set -eu
    for root in acacia acacia-runtime acacia-runtime-cdylib; do
        cargo deny --locked --manifest-path "crates/$root/Cargo.toml" --all-features --exclude-dev \
            --config .config/deny-player.toml check licenses bans
    done

[private]
_deps-lockfiles:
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
