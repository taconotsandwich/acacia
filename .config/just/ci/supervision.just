# The attempt deadline includes source setup, commands, output readers and
# artifact collection. Timeout cleanup gets at most two seconds of grace;
# it can never turn an overdue attempt into a pass.
[private]
_worker:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    source "$ACACIA_CI_RECIPES/process.sh"
    export ACACIA_ATTEMPT=${ACACIA_ATTEMPT:-$(cat /proc/sys/kernel/random/uuid)}
    inputs=${ACACIA_INPUT:-/input}; outputs=${ACACIA_RESULTS:-/results}; workspace=${ACACIA_WORKSPACE:-/workspace}
    name_check "$ACACIA_ATTEMPT"
    benchmark_job_lease=
    release_benchmark_job_lease() {
        if [[ -n $benchmark_job_lease && $benchmark_job_lease -ef /proc/self/fd/9 ]]; then
            rm -f -- "$benchmark_job_lease"
        fi
    }
    trap release_benchmark_job_lease EXIT
    if [[ -n ${ACACIA_BENCH_HOME:-} ]]; then
        mkdir -p "$ACACIA_BENCH_HOME/jobs"
        export ACACIA_BENCH_JOB_LEASE=$ACACIA_BENCH_HOME/jobs/$ACACIA_ATTEMPT.lock
        exec 9<>"$ACACIA_BENCH_JOB_LEASE"
        if ! flock -n 9; then
            printf 'CI benchmark job lease is held: %s\n' "$ACACIA_BENCH_JOB_LEASE" >&2
            cat "$ACACIA_BENCH_JOB_LEASE" >&2
            die "attempt $ACACIA_ATTEMPT already has a worker"
        fi
        benchmark_job_lease=$ACACIA_BENCH_JOB_LEASE
        : >"$ACACIA_BENCH_JOB_LEASE"
        jq -nc --arg attempt "$ACACIA_ATTEMPT" --argjson pid "$$" '{attempt:$attempt,pid:$pid,operation:"CI worker lifecycle"}' >&9
    fi
    spec=$(cat "$inputs/spec.json")
    deadline=$(jq -r .deadline <<<"$spec")
    directory=$outputs/$ACACIA_ATTEMPT
    export ACACIA_WORKER_CONTROL=$workspace/.ci-supervision-$ACACIA_ATTEMPT
    mkdir -p "$ACACIA_WORKER_CONTROL" "$outputs"
    started=$(now); interrupted=false; supervisor=
    cleanup() {
        [[ -z $supervisor ]] || kill -KILL -- "-$supervisor" 2>/dev/null || true
        for path in "$ACACIA_WORKER_CONTROL"/group-*; do
            read -r group <"$path"
            kill -KILL -- "-$group" 2>/dev/null || true
        done
    }
    trap 'cleanup; release_benchmark_job_lease' EXIT
    trap 'interrupted=true; [[ -z $supervisor ]] || kill -TERM -- "-$supervisor" 2>/dev/null || true' TERM INT
    setsid timeout --kill-after=2 "$deadline" bash "$CI_RECIPES/worker-runtime" _worker-attempt 9>&- &
    supervisor=$!
    code=0
    wait "$supervisor" || code=$?
    if $interrupted; then cleanup; wait "$supervisor" 2>/dev/null || true; fi
    # The command and reader groups may survive their supervising shell.
    # TERM was sent by timeout or cancellation; KILL closes every reader.
    cleanup
    elapsed=$(jq -n --argjson started "$started" --argjson finished "$(now)" '$finished-$started')
    timed_out=$(jq -n --argjson elapsed "$elapsed" --argjson deadline "$deadline" '$elapsed >= $deadline')
    progress='[]'
    [[ ! -f $ACACIA_WORKER_CONTROL/metrics.json ]] || progress=$(cat "$ACACIA_WORKER_CONTROL/metrics.json")
    result='{}'
    [[ ! -f $directory/result.json ]] || result=$(cat "$directory/result.json")
    jq -n --arg input_sha256 "${ACACIA_CONTRACT:?}" --argjson result "$result" --argjson spec "$spec" --arg attempt "$ACACIA_ATTEMPT" --argjson started "$started" --argjson finished "$(now)" \
        --argjson metrics "$progress" --argjson code "$code" --argjson timed_out "$timed_out" --argjson cancelled "$interrupted" --argjson elapsed "$elapsed" '
        {schema:1,input_sha256:$input_sha256,run:$spec.id,attempt:$attempt,source:$spec.source,image:$spec.image,started:$started,finished:$finished,metrics:$metrics,outcome:"infrastructure-failed",error:"worker finalization did not complete",artifacts:null} + $result |
        .supervision={deadline_seconds:$spec.deadline,elapsed_seconds:$elapsed,timed_out:$timed_out,exit_code:$code} |
        if $cancelled then .outcome="cancelled"
        elif $timed_out then
            .outcome=(if any(.metrics[]; .command_outcome == "failed") then "failed" else "timed-out" end) |
            .error="worker lifecycle deadline exceeded during execution or finalization"
        elif $code != 0 and .outcome == "passed" then .outcome="infrastructure-failed" | .error="worker finalization failed"
        else . end | .finished=$finished' >"$ACACIA_WORKER_CONTROL/final.json"
    # A timeout can interrupt the attempt before its own metadata check.
    # Apply the same reservation to the supervisor's fallback receipt.
    if (( $(stat -c %s "$ACACIA_WORKER_CONTROL/final.json") > 131072 )); then
        jq '.metrics=[] | .artifacts=null | if .outcome == "passed" then .outcome="infrastructure-failed" else . end | .error="result metadata exceeded its reservation"' "$ACACIA_WORKER_CONTROL/final.json" >"$ACACIA_WORKER_CONTROL/small.json"
        mv "$ACACIA_WORKER_CONTROL/small.json" "$ACACIA_WORKER_CONTROL/final.json"
    fi
    atomic "$directory/result.json" <"$ACACIA_WORKER_CONTROL/final.json"
    [[ $(jq -r .outcome "$directory/result.json") == passed ]]

[private]
_capture-output destination control limit:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    source "$ACACIA_CI_RECIPES/output.sh"
    output_control=$2; log_limit=$3
    capture_output "$1"
