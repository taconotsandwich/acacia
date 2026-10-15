[private]
_launch run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    exec 8>"$CI_STATE/.admission.lock" 9>"$CI_RUN/.launch.lock"
    flock 8; flock 9
    [[ ! -f $CI_RUN/cancelled.json && ! -f $CI_RUN/retained.json && ! -f $CI_RUN/submission-failed.json ]] || exit 0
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
    available=$(ci _available "$1" "$(jq -r .cpus <<<"$CI_SPEC")" "$(jq -r .memory_mib <<<"$CI_SPEC")")
    [[ $available == true ]] || exit 0
    attempt=$(( $(jq '.attempts|length' <<<"$launch") + 1 ))
    launch=$(jq --argjson at "$timestamp" --argjson attempt "$attempt" '.state="submitting" | .pending=true | .attempts += [{number:$attempt,started_at:$at,classification:"unknown"}]' <<<"$launch")
    printf '%s\n' "$launch" | atomic "$CI_RUN/launch.json"
    code=0
    if retained_log "$CI_RUN/launch-$attempt.log" ci _submit-run "$1"; then accepted; exit 0; else code=$?; fi
    error=$(head -c 8192 "$CI_RUN/launch-$attempt.log")
    classification=unknown
    if [[ $(jq -r .backend <<<"$CI_SPEC") == kubernetes ]] && [[ $error =~ Error\ from\ server\ \((Invalid|BadRequest|Unauthorized|MethodNotAllowed|NotFound)\) || $error == *'is invalid:'* || $error == *'error validating data:'* ]]; then classification=rejected; fi
    delay=$((1 << attempt)); ((delay <= 30)) || delay=30
    timestamp=$(date +%s)
    launch=$(jq --arg error "$error" --arg classification "$classification" --argjson code "$code" --argjson at "$timestamp" --argjson retry "$((timestamp+delay))" '
        .state="reconciling" | .next_retry=$retry | .attempts[-1] += {finished_at:$at,exit_code:$code,error:$error,classification:$classification}' <<<"$launch")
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
_submit-run run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    if [[ $(jq -r .backend <<<"$CI_SPEC") == kubernetes ]]; then
        ci _job "$1" | atomic "$CI_RUN/job.json"
        kube create -f "$CI_RUN/job.json"
    else
        ci _podman "$1"
    fi
