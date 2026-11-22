[private]
_launch run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    exec 8>"$CI_STATE/.admission.lock" 9>"$CI_RUN/.launch.lock"
    # Never wait for another launcher while holding global admission.
    flock -n 9 || exit 0
    [[ ! -f $CI_RUN/cancelled.json && ! -f $CI_RUN/retained.json && ! -f $CI_RUN/submission-failed.json ]] || exit 0
    source "$CI_RECIPES/inputs.sh"
    if ! input_check "$CI_RUN/input" "$(jq -r .input_sha256 "$CI_RUN/contract.json")"; then
        atomic "$CI_RUN/submission-failed.json" jq -n '{reason:"captured input contract is invalid",attempts:0}'
        exit 0
    fi
    launch='{"attempts":[],"pending":false,"next_retry":0}'
    [[ ! -f $CI_RUN/launch.json ]] || launch=$(cat "$CI_RUN/launch.json")
    accepted() {
        jq '{id:.id,backend:.backend}' <<<"$CI_SPEC" | atomic "$CI_RUN/submitted.json"
        jq --argjson at "$(now)" '.state="accepted" | .pending=false | .next_retry=0 | .accepted_at=$at' <<<"$launch" | atomic "$CI_RUN/launch.json"
    }
    failed() {
        jq '.state="failed" | .pending=false | .next_retry=0' <<<"$launch" | atomic "$CI_RUN/launch.json"
        jq '{reason:("submission failed: " + (.attempts[-1].error // "launch attempts exhausted")),attempts:(.attempts|length)}' <<<"$launch" | atomic "$CI_RUN/submission-failed.json"
    }
    execution_present() {
        jq -e '.runtime.job != null or .runtime.container != null or ((.runtime.pods.items // [])|length) > 0' <<<"$state" >/dev/null
    }
    # A missing response is not proof of a rejected request. Observe the
    # same identity before retrying, even after a controller interruption.
    state=$(ci _observe "$1") || exit 0
    if execution_present; then accepted; exit 0; fi
    [[ $(jq -r .outcome <<<"$state") == queued ]] || exit 0
    if [[ $(jq -r '.attempts[-1].classification // ""' <<<"$launch") == rejected ]] || (($(jq '.attempts|length' <<<"$launch") >= 5)); then failed; exit 0; fi
    timestamp=$(date +%s)
    ((timestamp >= $(jq .next_retry <<<"$launch"))) || exit 0
    flock -w 60 8
    [[ ! -f $CI_RUN/cancelled.json ]] || exit 0
    [[ ! -f $CI_STATE/draining.json ]] || exit 0
    available=$(ci _available "$1" "$(jq -r .cpus <<<"$CI_SPEC")" "$(jq -r .memory_mib <<<"$CI_SPEC")")
    [[ $available == true ]] || exit 0
    attempt=$(( $(jq '.attempts|length' <<<"$launch") + 1 ))
    deadline=$(jq -r '.submission_deadline // 60' <<<"$CI_SPEC")
    expires=$((timestamp+deadline+2))
    launch=$(jq --arg execution "$(cat /proc/sys/kernel/random/uuid)" --argjson at "$timestamp" --argjson attempt "$attempt" --argjson expires "$expires" '.execution_attempt=(.execution_attempt // $execution) | .state="submitting" | .pending=true | .next_retry=$expires | .attempts += [{number:$attempt,started_at:$at,expires_at:$expires,classification:"unknown"}]' <<<"$launch")
    printf '%s\n' "$launch" | atomic "$CI_RUN/launch.json"
    flock -u 8
    # Include log capture in the timeout, then reap the submission group
    # even if its leader exits before a TERM-ignoring child does.
    code=0
    started=$SECONDS
    setsid timeout --kill-after=2 "$deadline" just --tempdir /tmp --justfile "$CI_RECIPES/mod.just" _submit-attempt "$1" "$attempt" 8>&- 9>&- 2>/dev/null &
    submitter=$!
    trap 'kill -KILL -- "-$submitter" 2>/dev/null || true' EXIT
    wait "$submitter" || code=$?
    kill -KILL -- "-$submitter" 2>/dev/null || true
    trap - EXIT
    if ((code == 0)); then accepted; exit 0; fi
    error='submission exited before opening its diagnostic log'
    [[ ! -f $CI_RUN/launch-$attempt.log ]] || error=$(head -c 8192 "$CI_RUN/launch-$attempt.log")
    timed_out=false
    if ((SECONDS-started >= deadline && (code == 124 || code == 137))); then timed_out=true; error="submission deadline exceeded; runtime outcome unknown: $error"; fi
    classification=unknown
    if [[ $(jq -r .backend <<<"$CI_SPEC") == kubernetes ]] && [[ $error =~ Error\ from\ server\ \((Invalid|BadRequest|Unauthorized|MethodNotAllowed|NotFound)\) || $error == *'is invalid:'* || $error == *'error validating data:'* ]]; then classification=rejected; fi
    delay=$((1 << attempt)); ((delay <= 30)) || delay=30
    timestamp=$(date +%s)
    launch=$(jq --arg error "$error" --arg classification "$classification" --argjson timed_out "$timed_out" --argjson code "$code" --argjson at "$timestamp" --argjson retry "$((timestamp+delay))" '
        .state="reconciling" | .next_retry=$retry | .attempts[-1] += {finished_at:$at,exit_code:$code,timed_out:$timed_out,error:$error,classification:$classification}' <<<"$launch")
    printf '%s\n' "$launch" | atomic "$CI_RUN/launch.json"
    state=$(ci _observe "$1") || exit 0
    if execution_present; then accepted
    elif [[ $(jq -r .outcome <<<"$state") == queued ]]; then
        # Reconciliation positively confirmed absence. Unknown reads above
        # keep the reservation even when the retry count has been exhausted.
        if [[ $classification == unknown ]]; then
            launch=$(jq '.state="retrying" | .attempts[-1].classification="transient"' <<<"$launch")
            printf '%s\n' "$launch" | atomic "$CI_RUN/launch.json"
        fi
        if [[ $classification == rejected ]] || ((attempt >= 5)); then failed; fi
    fi

[private]
_submit-attempt run attempt:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    export ACACIA_CI_HOST_TIMEOUT=$(jq -r '.submission_deadline // 60' <<<"$CI_SPEC")
    export ACACIA_HOST_SUPERVISED=1
    retained_log "$CI_RUN/launch-$2.log" ci _submit-run "$1"

[private]
_submit-run run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    if [[ $(jq -r .backend <<<"$CI_SPEC") == kubernetes ]]; then
        atomic "$CI_RUN/job.json" ci _job "$1"
        kube create -f "$CI_RUN/job.json"
    else
        ci _container "$1"
    fi
