[private]
_verify-pipes root backend prefix:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    runs='[]'
    for mode in stdout stderr detached late; do
        command='trap "" TERM; echo $$ > held.pid; sleep 30'
        case $mode in
            stdout) command="bash -c '$command' &" ;;
            stderr) command="bash -c '$command' >/dev/null &" ;;
            detached) command="setsid bash -c '$command' &" ;;
            late) command="bash -c '${command/sleep 30/sleep 6}' &" ;;
        esac
        command+=' while [[ ! -f held.pid ]]; do sleep 0.02; done; exit 0'
        spec=$(ci submit --root "$1" --backend "$2" --cache-prefix "$3" --cpus 1 --memory-mib 1024 --deadline 3 --command bash -c "$command")
        run=$(jq -r .id <<<"$spec")
        result=$(ci wait "$run" --timeout 120) || true
        jq -e '(.outcome == "timed-out" or .outcome == "infrastructure-failed") and (.attempts|length) > 0 and all(.attempts[]; .metrics[0].exit_code == 0 and (.supervision.timed_out or .metrics[0].cleanup_forced) and .finished-.started < 8)' <<<"$result" >/dev/null || die "inherited $mode pipe was not bounded: $run"
        ci cleanup "$run" >/dev/null
        runs=$(jq -c --arg run "$run" '. + [$run]' <<<"$runs")
    done
    printf '%s\n' "$runs"

[private]
_verify-submission root backend prefix:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    export CI_REAL_PODMAN CI_REAL_KUBECTL CI_SUBMISSION_GATE=$temporary/gate
    CI_REAL_PODMAN=$(command -v podman); CI_REAL_KUBECTL=$(command -v kubectl)
    mkdir "$temporary/bin"
    cat >"$temporary/bin/runtime" <<'SH'
    #!/usr/bin/env bash
    set -eu
    name=${0##*/}; submit=false
    if [[ $name == podman ]]; then real=$CI_REAL_PODMAN; [[ $1 != run ]] || submit=true
    else real=$CI_REAL_KUBECTL; for argument in "$@"; do [[ $argument != create ]] || submit=true; done; fi
    if ! $submit; then exec "$real" "$@"; fi
    printf 'submit\n' >>"$CI_SUBMISSION_GATE.calls"
    [[ $CI_SUBMISSION_FAULT != after ]] || "$real" "$@"
    touch "$CI_SUBMISSION_GATE"
    trap '' TERM
    while :; do sleep 1; done
    SH
    chmod +x "$temporary/bin/runtime"
    ln -s runtime "$temporary/bin/podman"
    ln -s runtime "$temporary/bin/kubectl"
    runs='[]'
    for mode in before after; do
        rm -f "$CI_SUBMISSION_GATE" "$CI_SUBMISSION_GATE.calls"
        spec=$(ci _capture --root "$1" --backend "$2" --cache-prefix "$3" --cpus 1 --memory-mib 1024 --deadline 30 --submission-deadline 3 --command true)
        run=$(jq -r .id <<<"$spec")
        PATH="$temporary/bin:$PATH" CI_SUBMISSION_FAULT=$mode ci _launch "$run" &
        launcher=$!
        until=$((SECONDS+6))
        until [[ -f $CI_SUBMISSION_GATE ]]; do ((SECONDS < until)) || die "submission fixture did not reach $mode stall: $run"; sleep 0.05; done
        flock -w 1 "$CI_STATE/.admission.lock" true
        if [[ $mode == before ]]; then
            timeout 2 just --tempdir /tmp --justfile "$CI_RECIPES/mod.just" cancel "$run" >"$temporary/cancel.json"
            [[ -f $CI_STATE/runs/$run/cancelled.json ]] || die 'cancellation intent was delayed'
        fi
        wait "$launcher"
        jq -e '.attempts[0].timed_out' "$CI_STATE/runs/$run/launch.json" >/dev/null
        ci _launch "$run"
        [[ $(wc -l <"$CI_SUBMISSION_GATE.calls") == 1 ]] || die 'stalled submission was duplicated'
        result=$(ci wait "$run" --timeout 120) || true
        expected=passed; [[ $mode != before ]] || expected=cancelled
        [[ $(jq -r .outcome <<<"$result") == "$expected" ]] || die "unexpected submission recovery: $result"
        ci cleanup "$run" >/dev/null
        runs=$(jq -c --arg run "$run" '. + [$run]' <<<"$runs")
    done
    printf '%s\n' "$runs"
