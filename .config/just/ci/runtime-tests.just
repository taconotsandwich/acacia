[private]
_test-runtime:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    source "$CI_RECIPES/fixture.sh"
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    export ACACIA_CI_STATE=$temporary/state CI_RUNTIME_FIXTURE=$temporary
    CI_STATE=$ACACIA_CI_STATE
    mkdir -p "$temporary/bin" "$CI_STATE/runs/worker/input" "$CI_STATE/runs/worker/results"
    jq -n '{owner:"fixture",workers:1,worker_cpus:1,worker_memory_mib:1024,worker_disk_mib:1024}' >"$CI_STATE/config.json"
    jq -n '{id:"worker",backend:"container",cpus:1,memory_mib:1024}' >"$CI_STATE/runs/worker/input/spec.json"
    fixture_input worker container
    printf '{}\n' >"$CI_STATE/runs/worker/submitted.json"
    cat >"$temporary/bin/engine-stub" <<'SH'
    #!/usr/bin/env bash
    set -eu
    mode=$(cat "$CI_RUNTIME_FIXTURE/mode")
    printf '%s\n' "$*" >>"$CI_RUNTIME_FIXTURE/calls"
    case "$1 $2" in
        'container ls')
            if [[ $mode == storage-error ]]; then echo 'storage access denied' >&2; exit 1; fi
            echo worker-other
            [[ $mode == absent ]] || echo worker ;;
        'container inspect')
            if [[ $mode == inspect-error ]]; then echo 'inspection connection lost' >&2; exit 125; fi
            jq -n --arg mode "$mode" '[{Id:"container-worker",Config:{Env:["ACACIA_ATTEMPT=attempt"],Labels:{"acacia.ci.owner":"fixture"}},State:{Running:($mode == "running"),Status:(if $mode == "running" then "running" else "exited" end),ExitCode:0,OOMKilled:false}}]' ;;
        'stop --time') printf 'exited\n' >"$CI_RUNTIME_FIXTURE/mode" ;;
        'logs worker') echo 'retained runtime log' ;;
        'rm --volumes') printf 'absent\n' >"$CI_RUNTIME_FIXTURE/mode" ;;
        *) exit 125 ;;
    esac
    SH
    engine_stub "$temporary/bin/engine-stub"
    export PATH="$temporary/bin:$PATH"
    directory=$CI_STATE/runs/worker
    check() { "$@" >/dev/null || die "runtime assertion failed: $*"; }
    retry() { jq '.next_retry=0' "$directory/runtime-read.json" | atomic "$directory/runtime-read.json"; }
    printf 'storage-error\n' >"$temporary/mode"
    state=$(ci _observe worker)
    check jq -e '.outcome == "unknown" and .terminal == false' <<<"$state"
    check test "$(ci _available candidate 1 1024)" = false
    check test "$(wc -l <"$temporary/calls")" -eq 1
    check test ! -e "$directory/retained.json"
    check jq -e '.first_error.exit_code == 125 and .next_retry > .checked_at' "$directory/runtime-read.json"
    retry
    printf 'inspect-error\n' >"$temporary/mode"
    state=$(ci _observe worker)
    check jq -e '.outcome == "unknown" and .runtime.observation.last_error.operation == "inspect"' <<<"$state"
    ci cancel worker >/dev/null
    check test -f "$directory/cancelled.json"
    check test ! -f "$directory/cleaned.json"
    retry
    printf 'running\n' >"$temporary/mode"
    state=$(ci _observe worker)
    check jq -e '.outcome == "running" and .terminal == false' <<<"$state"
    check jq -e '.state == "present" and .consecutive_failures == 0 and (.errors|length) == 2' "$directory/runtime-read.json"
    ci cancel worker >/dev/null
    ci collect worker >/dev/null
    check jq -e '.terminal and .outcome == "cancelled"' "$directory/retained.json"
    check jq -e '.first_error.error == "storage access denied"' "$directory/results/controller/runtime-read.json"
    printf 'inspect-error\n' >"$temporary/mode"
    if ci cleanup worker >"$temporary/cleanup.log" 2>&1; then die 'cleanup accepted an unknown runtime state'; fi
    check test ! -f "$directory/cleaned.json"
    check test "$(ci _available candidate 1 1024)" = false
    retry
    printf 'absent\n' >"$temporary/mode"
    ci cleanup worker >/dev/null
    check test -f "$directory/cleaned.json"
    check test "$(ci _available candidate 1 1024)" = true
