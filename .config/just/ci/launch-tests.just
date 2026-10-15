[private]
_test-launch:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    temporary=$(mktemp -d)
    export ACACIA_CI_STATE=$temporary/state CI_LAUNCH_FIXTURE=$temporary/runtime
    CI_STATE=$ACACIA_CI_STATE
    stop_coordinator() {
        touch "$CI_STATE/.coordinator-stop"
        flock -w 10 "$CI_STATE/.coordinator.lock" true
    }
    trap 'stop_coordinator; rm -rf "$temporary"' EXIT
    mkdir -p "$temporary/bin" "$CI_STATE" "$CI_LAUNCH_FIXTURE"
    jq -n '{owner:"fixture",cluster:"fixture",namespace:"fixture",kubeconfig:"fixture",cpus:1,memory_mib:1024,max_runs:1}' >"$CI_STATE/config.json"
    cat >"$temporary/bin/kubectl" <<'SH'
    #!/usr/bin/env bash
    set -eu
    while [[ $1 == --* ]]; do
        case $1 in --kubeconfig|--context) shift 2 ;; *) shift ;; esac
    done
    case "$1 $2" in
        'get job')
            directory=$CI_LAUNCH_FIXTURE/$3
            if [[ $(cat "$directory/mode") == read-error ]]; then echo 'API temporarily unavailable' >&2; exit 1; fi
            if [[ -f $directory/job.json ]]; then
                if [[ -f $directory/completed ]]; then jq '.status.conditions=[{type:"Complete",status:"True"}]' "$directory/job.json"; else cat "$directory/job.json"; fi
            fi ;;
        'get pods'|'get events') printf '{"items":[]}\n' ;;
        'create -f')
            name=$(jq -r .metadata.name "$3")
            directory=$CI_LAUNCH_FIXTURE/$name
            count=0; [[ ! -f $directory/creates ]] || count=$(cat "$directory/creates")
            count=$((count+1)); printf '%s\n' "$count" >"$directory/creates"
            case $(cat "$directory/mode") in
                rejected) echo 'Error from server (Invalid): Job is invalid: bad field' >&2; exit 1 ;;
                transient) if ((count == 1)); then echo 'connection reset by peer' >&2; exit 1; fi ;;
                exhausted) echo 'request timeout' >&2; exit 1 ;;
                unknown) printf 'read-error\n' >"$directory/mode"; echo 'response lost' >&2; exit 1 ;;
            esac
            cp "$3" "$directory/job.json"
            if [[ $(cat "$directory/mode") == delayed ]]; then
                touch "$directory/accepted"
                until=$((SECONDS+5))
                until [[ -f $directory/release ]] || ((SECONDS >= until)); do sleep 0.05; done
                echo 'delayed response EOF after acceptance' >&2; exit 1
            fi
            if [[ $(cat "$directory/mode") == lost ]]; then echo 'response EOF after acceptance' >&2; exit 1; fi
            printf 'job/%s created\n' "$name" ;;
        'delete job') rm -f "$CI_LAUNCH_FIXTURE/$3/job.json" ;;
        *) echo "unexpected kubectl call: $*" >&2; exit 1 ;;
    esac
    SH
    chmod +x "$temporary/bin/kubectl"
    export PATH="$temporary/bin:$PATH"
    check() { "$@" >/dev/null || die "launch assertion failed: $*"; }
    fixture() {
        mkdir -p "$CI_STATE/runs/$1/input" "$CI_STATE/runs/$1/results" "$CI_LAUNCH_FIXTURE/$1"
        jq -n --arg id "$1" '{id:$id,backend:"kubernetes",cpus:1,memory_mib:1024,disk_mib:1024,output_mib:1,jobs:1,deadline:30,image:("worker@sha256:"+("a"*64)),cache_prefix:"fixture"}' >"$CI_STATE/runs/$1/input/spec.json"
        printf '{}\n' >"$CI_STATE/runs/$1/queued.json"
        printf '%s\n' "$2" >"$CI_LAUNCH_FIXTURE/$1/mode"
    }
    retry() { jq '.next_retry=0' "$CI_STATE/runs/$1/launch.json" | atomic "$CI_STATE/runs/$1/launch.json"; }
    complete() {
        mkdir -p "$CI_STATE/runs/$1/results/attempt"
        printf '{"outcome":"passed"}\n' >"$CI_STATE/runs/$1/results/attempt/result.json"
        touch "$CI_LAUNCH_FIXTURE/$1/completed"
        ci collect "$1" >/dev/null
        ci cleanup "$1" >/dev/null
    }
    for name in review- -review 'UPPER' ''; do
        if (name_check "$name") >/dev/null 2>&1; then die "invalid name accepted: $name"; fi
    done
    name_check a
    name_check "$(printf 'a%.0s' {1..63})"
    if (name_check "$(printf 'a%.0s' {1..64})") >/dev/null 2>&1; then die 'oversized name accepted'; fi
    fixture rejected rejected
    ci _launch rejected
    check jq -e '.state == "failed" and .pending == false and (.attempts|length) == 1 and .attempts[0].classification == "rejected"' "$CI_STATE/runs/rejected/launch.json"
    timeout 15 just --tempdir /tmp --justfile "$CI_RECIPES/mod.just" drain >/dev/null
    stop_coordinator
    check test -f "$CI_STATE/runs/rejected/cleaned.json"
    check jq -e '.terminal and .outcome == "infrastructure-failed" and (.reason|contains("Invalid"))' "$CI_STATE/runs/rejected/retained.json"
    check test "$(cat "$CI_LAUNCH_FIXTURE/rejected/creates")" -eq 1
    fixture transient transient
    ci _launch transient
    check jq -e '.pending and .attempts[0].classification == "transient" and .next_retry > .attempts[0].finished_at' "$CI_STATE/runs/transient/launch.json"
    ci _launch transient
    check test "$(cat "$CI_LAUNCH_FIXTURE/transient/creates")" -eq 1
    check test "$(ci _available unrelated 1 1024)" = false
    retry transient
    ci _launch transient
    check test -f "$CI_STATE/runs/transient/submitted.json"
    complete transient
    check jq -e '.state == "accepted" and (.attempts|length) == 2 and (.attempts[0].error|contains("connection reset"))' "$CI_STATE/runs/transient/results/controller/launch.json"
    fixture lost lost
    ci _launch lost
    ci _launch lost
    check test "$(cat "$CI_LAUNCH_FIXTURE/lost/creates")" -eq 1
    check jq -e '.state == "accepted" and (.attempts[0].error|contains("EOF"))' "$CI_STATE/runs/lost/launch.json"
    complete lost
    fixture delayed delayed
    ci _launch delayed &
    launcher=$!
    until=$((SECONDS+5))
    until [[ -f $CI_LAUNCH_FIXTURE/delayed/accepted ]]; do
        ((SECONDS < until)) || die 'delayed submission did not reach the server'
        sleep 0.05
    done
    mkdir -p "$CI_STATE/runs/delayed/results/attempt"
    printf '{"outcome":"passed"}\n' >"$CI_STATE/runs/delayed/results/attempt/result.json"
    touch "$CI_LAUNCH_FIXTURE/delayed/completed"
    ci collect delayed >/dev/null &
    collector=$!
    sleep 0.2
    check test ! -f "$CI_STATE/runs/delayed/retained.json"
    touch "$CI_LAUNCH_FIXTURE/delayed/release"
    wait "$launcher"
    wait "$collector"
    check jq -e '.state == "accepted" and (.attempts[0].error|contains("delayed response EOF"))' "$CI_STATE/runs/delayed/results/controller/launch.json"
    ci cleanup delayed >/dev/null
    fixture unknown unknown
    ci _launch unknown 2>"$temporary/unavailable.log"
    retry unknown
    ci _launch unknown 2>>"$temporary/unavailable.log"
    check test ! -f "$CI_STATE/runs/unknown/submission-failed.json"
    check jq -e '.pending and (.attempts|length) == 1' "$CI_STATE/runs/unknown/launch.json"
    printf 'accepted\n' >"$CI_LAUNCH_FIXTURE/unknown/mode"
    ci _launch unknown
    complete unknown
    fixture exhausted exhausted
    for i in {1..5}; do ci _launch exhausted; retry exhausted; done
    check jq -e '.state == "failed" and .pending == false and (.attempts|length) == 5' "$CI_STATE/runs/exhausted/launch.json"
    ci collect exhausted >/dev/null
    ci cleanup exhausted >/dev/null
    check test "$(ci _available unrelated 1 1024)" = true
