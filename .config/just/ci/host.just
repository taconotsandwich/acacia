# Bound the complete host command and its log readers, including descendants
# that retain pipe descriptors after the command's foreground process exits.
[private]
_host seconds mode destination +args:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    seconds=$1; shift
    positive deadline "$seconds"
    child=
    export ACACIA_HOST_CONTROL=$(mktemp -d)
    cleanup() {
        [[ -z $child ]] || kill -KILL -- "-$child" 2>/dev/null || true
        rm -rf "$ACACIA_HOST_CONTROL"
    }
    trap cleanup EXIT
    trap 'cleanup; exit 143' TERM INT
    setsid timeout --kill-after=2 "$seconds" just --quiet --tempdir /tmp --justfile "$CI_RECIPES/mod.just" _host-exec "$@" <&0 &
    child=$!
    code=0
    wait "$child" || code=$?
    cleanup
    wait "$child" 2>/dev/null || true
    exit "$code"

[private]
_host-exec mode destination +args:
    #!/usr/bin/env bash
    set -euo pipefail
    export ACACIA_HOST_SUPERVISED=1
    mode=$1; destination=$2; shift 2
    if [[ $mode == raw ]]; then
        mkfifo "$ACACIA_HOST_CONTROL/out" "$ACACIA_HOST_CONTROL/error"
        cat <"$ACACIA_HOST_CONTROL/out" &
        output=$!
        cat <"$ACACIA_HOST_CONTROL/error" >&2 &
        errors=$!
        code=0
        "$@" >"$ACACIA_HOST_CONTROL/out" 2>"$ACACIA_HOST_CONTROL/error" || code=$?
        wait "$output" "$errors"
        exit "$code"
    fi
    [[ $mode == log ]]
    "$@" 2>&1 | {
        head -c 1048576 >"$destination"
        if [[ $(dd bs=1 count=1 status=none | wc -c) != 0 ]]; then
            printf '{"truncated":true,"limit_bytes":1048576}\n' >"$destination.overflow.json"
        fi
        cat >/dev/null
    }
