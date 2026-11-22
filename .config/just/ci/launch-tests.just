[private]
_test-launch:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    source "$CI_RECIPES/fixture.sh"
    temporary=$(mktemp -d)
    export ACACIA_CI_STATE=$temporary/state CI_LAUNCH_FIXTURE=$temporary/runtime
    CI_STATE=$ACACIA_CI_STATE
    stop_coordinator() {
        touch "$CI_STATE/.coordinator-stop"
        flock -w 10 "$CI_STATE/.coordinator.lock" true
    }
    cleanup() {
        for name in delayed stalled accepted-stall; do
            [[ ! -d $CI_LAUNCH_FIXTURE/$name ]] || touch "$CI_LAUNCH_FIXTURE/$name/release"
        done
        [[ -z ${launcher:-} ]] || wait "$launcher" || true
        [[ -z ${collector:-} ]] || wait "$collector" || true
        stop_coordinator
        rm -rf "$temporary"
    }
    trap cleanup EXIT
    mkdir -p "$temporary/bin" "$CI_STATE" "$CI_LAUNCH_FIXTURE"
    jq -n '{owner:"fixture",cluster:"fixture",namespace:"fixture",kubeconfig:"fixture",workers:1,worker_cpus:1,worker_memory_mib:1024,worker_disk_mib:1024}' >"$CI_STATE/config.json"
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
        'get pods')
            name=${*: -3:1}; name=${name#acacia.ci.run=}
            if [[ -f $CI_LAUNCH_FIXTURE/$name/job.json ]]; then
                jq -n --arg name "$name" '{items:[{metadata:{name:($name+"-pod"),uid:"attempt",labels:{"acacia.ci.owner":"fixture","acacia.ci.run":$name}},status:{phase:"Succeeded"}}]}'
            else printf '{"items":[]}\n'; fi ;;
        'get events') printf '{"items":[]}\n' ;;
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
            jq '.metadata.uid="job-fixture"' "$3" >"$directory/job.json"
            if [[ $(cat "$directory/mode") == delayed ]]; then
                touch "$directory/accepted"
                until [[ -f $directory/release ]]; do sleep 0.05; done
                echo 'delayed response EOF after acceptance' >&2; exit 1
            fi
            if [[ $(cat "$directory/mode") == lost ]]; then echo 'response EOF after acceptance' >&2; exit 1; fi
            printf 'job/%s created\n' "$name" ;;
        'delete job') rm -f "$CI_LAUNCH_FIXTURE/$3/job.json" ;;
        *) echo "unexpected kubectl call: $*" >&2; exit 1 ;;
    esac
    SH
    export CI_LAUNCH_FLOCK
    CI_LAUNCH_FLOCK=$(command -v flock)
    cat >"$temporary/bin/flock" <<'SH'
    #!/usr/bin/env bash
    set -eu
    path=$(readlink "/proc/self/fd/${*: -1}") || path=
    if [[ ${CI_LAUNCH_COLLECTOR:-false} == true && $path == "$ACACIA_CI_STATE/runs/delayed/.launch.lock" && $1 != -u ]]; then
        # Prove the collector reached the launch lock while its response is held.
        if "$CI_LAUNCH_FLOCK" -n "${*: -1}"; then echo 'collector did not wait for the launch response' >&2; exit 1; fi
        touch "$CI_LAUNCH_FIXTURE/delayed/collector-waiting"
    fi
    exec "$CI_LAUNCH_FLOCK" "$@"
    SH
    chmod +x "$temporary/bin/kubectl" "$temporary/bin/flock"
    cat >"$temporary/bin/engine-stub" <<'SH'
    #!/usr/bin/env bash
    set -eu
    case "$1 $2" in
        'container ls')
            name=${5#name=}
            directory=$CI_LAUNCH_FIXTURE/$name
            if [[ -f $directory/stalled-pid ]]; then
                touch "$directory/settled"
                until [[ -f $directory/release ]]; do sleep 0.02; done
            fi
            [[ ! -f $directory/container ]] || printf '%s\n' "$name" ;;
        'container inspect')
            running=true; status=running
            if [[ -f $CI_LAUNCH_FIXTURE/$3/completed ]]; then running=false; status=exited; fi
            jq -n --arg attempt "$(jq -r .execution_attempt "$ACACIA_CI_STATE/runs/$3/launch.json")" --argjson running "$running" --arg status "$status" '[{Id:"container-fixture",Config:{Env:[("ACACIA_ATTEMPT="+$attempt)],Labels:{"acacia.ci.owner":"fixture"}},State:{Running:$running,Status:$status,ExitCode:0}}]' ;;
        'run -d')
            while [[ $1 != --name ]]; do shift; done
            directory=$CI_LAUNCH_FIXTURE/$2
            printf 'create\n' >>"$directory/creates"
            [[ $(cat "$directory/mode") != accepted-stall ]] || touch "$directory/container"
            printf '%s\n' "$$" >"$directory/stalled-pid"
            trap '' TERM
            while :; do sleep 1; done ;;
        'logs stalled'|'logs accepted-stall') echo 'submission fixture log' ;;
        'rm --volumes') rm -f "$CI_LAUNCH_FIXTURE/$3/container" ;;
        *) exit 125 ;;
    esac
    SH
    engine_stub "$temporary/bin/engine-stub"
    export PATH="$temporary/bin:$PATH"
    check() { "$@" >/dev/null || die "launch assertion failed: $*"; }
    fixture() {
        mkdir -p "$CI_STATE/runs/$1/input" "$CI_STATE/runs/$1/results" "$CI_LAUNCH_FIXTURE/$1"
        jq -n --arg id "$1" '{id:$id,backend:"kubernetes",cpus:1,memory_mib:1024,disk_mib:1024,output_mib:1,deadline:30,image:("worker@sha256:"+("a"*64)),cache_prefix:"fixture"}' >"$CI_STATE/runs/$1/input/spec.json"
        fixture_input "$1" kubernetes
        printf '{}\n' >"$CI_STATE/runs/$1/queued.json"
        printf '%s\n' "$2" >"$CI_LAUNCH_FIXTURE/$1/mode"
    }
    retry() { jq '.next_retry=0' "$CI_STATE/runs/$1/launch.json" | atomic "$CI_STATE/runs/$1/launch.json"; }
    # The backoff is a deadline on the wall clock, which a loaded host can pass
    # before the next launch starts. Move it out of reach to test the wait.
    backing_off() { jq '.next_retry=(now|floor)+3600' "$CI_STATE/runs/$1/launch.json" | atomic "$CI_STATE/runs/$1/launch.json"; }
    complete() {
        fixture_result "$1"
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
    backing_off transient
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
    until [[ -f $CI_LAUNCH_FIXTURE/delayed/accepted ]]; do
        kill -0 "$launcher" 2>/dev/null || die 'launcher exited before the delayed submission reached the server'
        sleep 0.05
    done
    fixture_result delayed
    touch "$CI_LAUNCH_FIXTURE/delayed/completed"
    CI_LAUNCH_COLLECTOR=true ci collect delayed >/dev/null &
    collector=$!
    until [[ -f $CI_LAUNCH_FIXTURE/delayed/collector-waiting ]]; do
        kill -0 "$collector" 2>/dev/null || die 'collector exited before waiting for the launch response'
        kill -0 "$launcher" 2>/dev/null || die 'launcher exited before the delayed response was released'
        sleep 0.05
    done
    check test ! -f "$CI_STATE/runs/delayed/retained.json"
    touch "$CI_LAUNCH_FIXTURE/delayed/release"
    wait "$launcher"
    wait "$collector"
    launcher=; collector=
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
    jq '.workers=2' "$CI_STATE/config.json" | atomic "$CI_STATE/config.json"
    for name in stalled accepted-stall; do
        fixture "$name" "$name"
        jq '.backend="container" | .submission_deadline=2' "$CI_STATE/runs/$name/input/spec.json" | atomic "$CI_STATE/runs/$name/input/spec.json"
        seal_input "$CI_STATE/runs/$name/input"
        # Hold reconciliation after the real submission timeout has reaped
        # its process group. Independent work and cancellation must return
        # before releasing it, however long their own durable writes take.
        # This observation is fixture-controlled, so it needs no host timer.
        ACACIA_HOST_SUPERVISED=1 ci _launch "$name" &
        launcher=$!
        until [[ -f $CI_LAUNCH_FIXTURE/$name/settled ]]; do
            kill -0 "$launcher" 2>/dev/null || die 'launcher exited before the submission settled'
            sleep 0.05
        done
        check flock -n "$CI_STATE/.admission.lock" true
        check test "$(ci _available unrelated 1 1024)" = true
        if [[ $name == stalled ]]; then
            fixture unrelated accepted
            ci _launch unrelated
            check test -f "$CI_STATE/runs/unrelated/submitted.json"
            ci cancel "$name" >"$temporary/cancel.json"
            check test -f "$CI_STATE/runs/$name/cancelled.json"
            check jq -e '.outcome == "cancelling" and .terminal == false' "$temporary/cancel.json"
            complete unrelated
        fi
        touch "$CI_LAUNCH_FIXTURE/$name/release"
        wait "$launcher"
        launcher=
        state=$(ps -o stat= -p "$(cat "$CI_LAUNCH_FIXTURE/$name/stalled-pid")") || true
        [[ -z $state || $state == Z* ]] || die 'timed-out submission process survived'
        check jq -e '.attempts[0].timed_out and (.attempts[0].error|contains("deadline"))' "$CI_STATE/runs/$name/launch.json"
        if [[ $name == accepted-stall ]]; then
            ci _launch "$name"
            check test "$(wc -l <"$CI_LAUNCH_FIXTURE/$name/creates")" -eq 1
            complete "$name"
        else ci collect "$name" >/dev/null; ci cleanup "$name" >/dev/null; fi
    done
