# Show a recorded run's queue state, attempts and final outcome.
[group("runs")]
status run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    ci _observe "$1" | jq 'del(.runtime)'

[private]
_observe run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    exec 4>"$CI_RUN/.observation.lock"
    flock -w 60 4
    if [[ -f $CI_RUN/retained.json ]]; then receipt_check || die "invalid retained result"; cat "$CI_RUN/retained.json"; exit 0; fi
    attempts='[]'
    cancelled=false; submitted=false; present=false; completed=false; passed=false
    [[ ! -f $CI_RUN/cancelled.json ]] || cancelled=true
    [[ ! -f $CI_RUN/submitted.json ]] || submitted=true
    runtime='{}'; reason=null
    if [[ $(jq -r .backend <<<"$CI_SPEC") == kubernetes ]]; then
        object=$(kube get job "$1" -n "$CI_NAMESPACE" -o json --ignore-not-found)
        if [[ -n $object ]]; then
            present=true
            owned "$(jq -r '.metadata.labels["acacia.ci.owner"]' <<<"$object")"
            condition=$(jq -c '[.status.conditions[]? | select((.type == "Complete" or .type == "Failed") and .status == "True")][0] // {}' <<<"$object")
            completed=$(jq 'has("type")' <<<"$condition")
            passed=$(jq '.type == "Complete"' <<<"$condition")
            reason=$(jq '.reason // null' <<<"$condition")
        fi
        pods=$(kube get pods -n "$CI_NAMESPACE" -l "acacia.ci.run=$1" -o json)
        pods_owned "$1" "$pods"
        # A deleted Job can still have terminating Pods writing their results.
        if [[ -z $object ]] && jq -e '.items | length > 0' <<<"$pods" >/dev/null; then
            present=true
            completed=$(jq 'all(.items[]; .status.phase == "Succeeded" or .status.phase == "Failed")' <<<"$pods")
            reason='"execution Job is absent; owned Pods remain"'
        elif ! jq -e 'all(.items[]; .status.phase == "Succeeded" or .status.phase == "Failed")' <<<"$pods" >/dev/null; then completed=false; fi
        runtime=$(jq -n --argjson job "${object:-null}" --argjson pods "$pods" '{job:$job,pods:$pods}')
    else
        observation=$(ci _container-observe "$1" "$CI_RUN/runtime-read.json")
        if [[ $(jq -r .state <<<"$observation") == unknown ]]; then
            jq -n --arg id "$1" --argjson attempts "$attempts" --argjson observation "$observation" \
                '{id:$id,terminal:false,outcome:"unknown",reason:"runtime inspection failed; reservation retained",attempts:$attempts,runtime:{observation:$observation}}'
            exit 0
        fi
        if [[ $(jq -r .state <<<"$observation") == present ]]; then
            present=true
            object=$(jq .container <<<"$observation")
            owned "$(jq -r '.Config.Labels["acacia.ci.owner"]' <<<"$object")"
            completed=$(jq '.State.Status == "exited" or .State.Status == "stopped"' <<<"$object")
            passed=$(jq '.State.ExitCode == 0' <<<"$object")
            reason=$(jq 'if .State.OOMKilled then "OOMKilled" else .State.Error // null end' <<<"$object")
            runtime=$(jq '{container:.}' <<<"$object")
        fi
    fi
    # Runtime termination comes first. Only then can result files form a
    # settled snapshot; a worker may publish its result during observation.
    ci _execution "$1" <<<"$runtime"
    snapshot='[]'; errors='[]'
    if $completed || ! $present; then
        before=$(inventory "$CI_RUN/results" controller | jq -s .) || die "cannot enumerate settled evidence"
        evidence=$(ci _attempts "$1")
        attempts=$(jq .attempts <<<"$evidence"); errors=$(jq .evidence_errors <<<"$evidence")
        snapshot=$(inventory "$CI_RUN/results" controller | jq -s .) || die "cannot verify settled evidence"
        [[ $before == "$snapshot" ]] || die "attempt evidence changed during observation; reconcile again"
        source "$CI_RECIPES/inputs.sh"
        if ! input_check "$CI_RUN/input" "$(jq -r .input_sha256 "$CI_RUN/contract.json")"; then errors=$(jq '. + ["captured input contract is invalid"]' <<<"$errors"); fi
    fi
    cancelled=false
    [[ ! -f $CI_RUN/cancelled.json ]] || cancelled=true
    outcome=running
    if ! $present; then
        reason='"execution object is absent"'
        if $cancelled && [[ -f $CI_RUN/launch.json ]] && jq -e --argjson at "$(now)" '.state == "submitting" and .attempts[-1].expires_at > $at' "$CI_RUN/launch.json" >/dev/null; then outcome=cancelling
        elif $cancelled; then outcome=cancelled; completed=true
        elif [[ -f $CI_RUN/submission-failed.json ]]; then outcome=infrastructure-failed; completed=true; reason=$(jq .reason "$CI_RUN/submission-failed.json")
        elif $submitted || [[ $snapshot != '[]' ]]; then outcome=infrastructure-failed; completed=true
        else outcome=queued; fi
    elif $completed; then
        if $cancelled; then outcome=cancelled
        elif [[ $reason == '"DeadlineExceeded"' ]]; then outcome=timed-out
        elif [[ $reason == '"OOMKilled"' ]]; then outcome=infrastructure-failed
        elif [[ $errors != '[]' ]]; then outcome=infrastructure-failed
        elif $passed && jq -e 'length > 0 and all(.[]; .outcome == "passed")' <<<"$attempts" >/dev/null; then outcome=passed
        else outcome=$(jq -r '[.[] | select(.outcome != "passed") | .outcome][0] // "infrastructure-failed"' <<<"$attempts"); fi
    fi
    jq -n --arg id "$1" --arg outcome "$outcome" --argjson terminal "$completed" --argjson reason "$reason" --argjson attempts "$attempts" --argjson runtime "$runtime" --argjson errors "$errors" --argjson snapshot "$snapshot" \
        '{id:$id,terminal:$terminal,outcome:$outcome,reason:$reason,attempts:$attempts,runtime:$runtime,evidence_errors:$errors,attempt_inventory:$snapshot}'

# Retain terminal runtime evidence and publish its content-hashed receipt.
[group("runs")]
collect run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    # A fast worker can finish before its create response arrives. Wait for
    # that response to be recorded before freezing the launch evidence.
    exec 8>"$CI_RUN/.launch.lock" 9>"$CI_RUN/.collect.lock"
    flock -w 60 8; flock -w 60 9
    if [[ -f $CI_RUN/retained.json ]]; then receipt_check || die "invalid retained result"; cat "$CI_RUN/retained.json"; exit 0; fi
    result=$(ci _observe "$1")
    if [[ $(jq -r .terminal <<<"$result") != true ]]; then printf '%s\n' "$result"; exit 0; fi
    evidence=$CI_RUN/results/controller
    mkdir -p "$evidence"
    jq '.runtime // {}' <<<"$result" | atomic "$evidence/runtime.json"
    [[ ! -f $CI_RUN/runtime-read.json ]] || atomic "$evidence/runtime-read.json" <"$CI_RUN/runtime-read.json"
    [[ ! -f $CI_RUN/launch.json ]] || atomic "$evidence/launch.json" <"$CI_RUN/launch.json"
    atomic "$evidence/execution.json" cat "$CI_RUN/execution.json"
    atomic "$evidence/input-manifest.json" cat "$CI_RUN/input/manifest.json"
    atomic "$evidence/contract.json" cat "$CI_RUN/contract.json"
    for path in "$CI_RUN"/launch-*.log*; do cp -- "$path" "$evidence/"; done
    if [[ $(jq -r .backend <<<"$CI_SPEC") == kubernetes ]]; then
        pods=$(kube get pods -n "$CI_NAMESPACE" -l "acacia.ci.run=$1" -o json)
        while IFS= read -r name; do
            containers=(seed-home worker)
            if jq -e '.android != null' <<<"$CI_SPEC" >/dev/null; then containers+=(android); fi
            for container in "${containers[@]}"; do retained_log "$evidence/$name-$container.log" kube logs "$name" -n "$CI_NAMESPACE" -c "$container" || true; done
        done < <(jq -r '.items[].metadata.name' <<<"$pods")
        atomic "$evidence/events.json" kube get events -n "$CI_NAMESPACE" -o json
    else
        retained_log "$evidence/container.log" engine logs "$1" || true
    fi
    files=$(inventory "$CI_RUN/results" | jq -s .) || die "cannot inventory results; retention refused"
    jq -e --argjson files "$files" '.attempt_inventory == ($files | map(select(.path|startswith("controller/")|not)))' <<<"$result" >/dev/null || die "attempt inventory changed before retention; reconcile again"
    exec 5>"$CI_RUN/.decision.lock"
    flock -w 60 5
    # Cancellation intent and immutable retention share only this short
    # record transaction. Neither waits here for a runtime operation.
    if [[ -f $CI_RUN/cancelled.json ]]; then result=$(jq '.outcome="cancelled"' <<<"$result"); fi
    contract=$(jq -r .input_sha256 "$CI_RUN/contract.json")
    receipt=$(jq --arg contract "$contract" --argjson spec "$CI_SPEC" --argjson files "$files" --argjson retained_at "$(now)" \
        'del(.runtime,.attempt_inventory) | . + {schema:1,input_sha256:$contract,source:$spec.source,image:$spec.image,retained_at:$retained_at,files:$files}' <<<"$result")
    jq -e -L "$CI_RECIPES" --argjson spec "$CI_SPEC" --arg contract "$contract" 'include "evidence"; valid_receipt($spec;$contract)' <<<"$receipt" >/dev/null || die "invalid retained result"
    atomic "$CI_RUN/retained.json" <<<"$receipt"
    cat "$CI_RUN/retained.json"

# Remove execution objects only after checking their retained evidence.
[group("runs")]
cleanup run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    exec 9>"$CI_RUN/.cleanup.lock"
    flock -w 60 9
    [[ -f $CI_RUN/retained.json ]] || die "collect terminal results before cleanup"
    receipt_check || die "invalid retention record; cleanup refused"
    files=$(inventory "$CI_RUN/results" | jq -s .) || die "cannot verify results; cleanup refused"
    jq -e --argjson files "$files" '.terminal == true and (.files | sort_by(.path)) == ($files | sort_by(.path))' "$CI_RUN/retained.json" >/dev/null || die "retained evidence changed; cleanup refused"
    if [[ $(jq -r .outcome "$CI_RUN/retained.json") == passed ]]; then
        evidence=$(ci _attempts "$1")
        jq -e --argjson evidence "$evidence" '.attempts==$evidence.attempts and $evidence.evidence_errors==[]' "$CI_RUN/retained.json" >/dev/null || die "passing verdict differs from attempt evidence"
        source "$CI_RECIPES/inputs.sh"
        input_check "$CI_RUN/input" "$(jq -r .input_sha256 "$CI_RUN/contract.json")" || die "passing input contract changed"
    fi
    if [[ $(jq -r .backend <<<"$CI_SPEC") == kubernetes ]]; then
        object=$(kube get job "$1" -n "$CI_NAMESPACE" -o json --ignore-not-found)
        if [[ -n $object ]]; then
            owned "$(jq -r '.metadata.labels["acacia.ci.owner"]' <<<"$object")"
            [[ $(jq -r .metadata.uid <<<"$object") == "$(jq -r .job_uid "$CI_RUN/results/controller/execution.json")" ]] || die "Job identity changed after retention"
            kube delete job "$1" -n "$CI_NAMESPACE" --cascade=foreground --wait=true --timeout=60s >&2
        fi
        pods=$(kube get pods -n "$CI_NAMESPACE" -l "acacia.ci.run=$1" -o json)
        pods_owned "$1" "$pods"
        jq -e --argjson pods "$pods" 'all($pods.items[]; .metadata.uid as $id | $ARGS.named.expected | index($id) != null)' --argjson expected "$(jq .attempts "$CI_RUN/results/controller/execution.json")" <<<null >/dev/null || die "orphan Pod identity changed after retention"
        jq -e 'all(.items[]; .status.phase == "Succeeded" or .status.phase == "Failed")' <<<"$pods" >/dev/null || die "owned Pods are still active; cleanup refused"
        while IFS= read -r name; do kube delete pod "$name" -n "$CI_NAMESPACE" --wait=true --timeout=60s >&2; done < <(jq -r '.items[].metadata.name' <<<"$pods")
        object=$(kube get job "$1" -n "$CI_NAMESPACE" -o json --ignore-not-found)
        pods=$(kube get pods -n "$CI_NAMESPACE" -l "acacia.ci.run=$1" -o json)
        [[ -z $object ]] && jq -e '.items|length == 0' <<<"$pods" >/dev/null || die "execution removal is not confirmed"
    else
        observation=$(ci _container-observe "$1" "$CI_RUN/runtime-read.json")
        [[ $(jq -r .state <<<"$observation") != unknown ]] || die "runtime inspection failed; cleanup and reservation retained"
        if [[ $(jq -r .state <<<"$observation") == present ]]; then
            owned "$(jq -r '.container.Config.Labels["acacia.ci.owner"]' <<<"$observation")"
            [[ $(jq -r .container.Id <<<"$observation") == "$(jq -r .container_id "$CI_RUN/results/controller/execution.json")" ]] || die "container identity changed after retention"
            jq -e '.container.State.Running == false' <<<"$observation" >/dev/null || die "refusing to remove a running worker"
            code=0
            engine rm --volumes "$1" >&2 || code=$?
            atomic "$CI_RUN/removal.json" jq -n --argjson code "$code" '{exit_code:$code,state:"reconciling"}'
            observation=$(ci _container-observe "$1" "$CI_RUN/runtime-read.json")
            [[ $(jq -r .state <<<"$observation") == absent ]] || die "removal outcome is uncertain; reservation retained"
        fi
    fi
    jq -n --argjson cleaned_at "$(now)" '{cleaned_at:$cleaned_at}' | atomic "$CI_RUN/cleaned.json"
    jq --arg results "$CI_RUN/results" '{id:.id,outcome:.outcome,cleaned:true,results:$results}' "$CI_RUN/retained.json"

# Cancel queued or running work, preserving cancellation evidence first.
[group("runs")]
cancel run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    exec 5>"$CI_RUN/.decision.lock"
    flock -w 60 5
    if [[ -f $CI_RUN/retained.json ]]; then receipt_check || die "invalid retained result"; cat "$CI_RUN/retained.json"; exit 0; fi
    # Intent never waits for external submission or observation. The next
    # wait or drain finishes cancellation once the bounded launcher settles.
    jq -n --argjson requested_at "$(now)" '{requested_at:$requested_at}' | atomic "$CI_RUN/cancelled.json"
    flock -u 5
    exec 9>"$CI_RUN/.launch.lock" 6>"$CI_RUN/.collect.lock"
    if ! flock -n 9; then
        jq -n --arg id "$1" '{id:$id,terminal:false,outcome:"cancelling",reason:"cancellation recorded; launch reconciliation pending"}'
        exit 0
    fi
    flock -w 60 6
    state=$(ci _observe "$1")
    if [[ $(jq -r .terminal <<<"$state") == true ]]; then flock -u 6; flock -u 9; ci collect "$1"; exit 0; fi
    if [[ $(jq -r .outcome <<<"$state") == unknown ]]; then flock -u 6; printf '%s\n' "$state"; exit 0; fi
    if [[ $(jq -r .outcome <<<"$state") == cancelling ]]; then printf '%s\n' "$state"; exit 0; fi
    if [[ $(jq -r .outcome <<<"$state") == queued ]]; then flock -u 6; flock -u 9; ci collect "$1"; exit 0; fi
    mkdir -p "$CI_RUN/results/controller"
    printf '%s\n' "$state" | atomic "$CI_RUN/results/controller/before-cancel.json"
    if [[ $(jq -r .backend <<<"$CI_SPEC") == kubernetes ]]; then
        atomic "$CI_RUN/results/controller/cancel-pods.json" kube get pods -n "$CI_NAMESPACE" -l "acacia.ci.run=$1" -o json
        while IFS= read -r name; do retained_log "$CI_RUN/results/controller/$name-cancel.log" kube logs "$name" -n "$CI_NAMESPACE" -c worker || true; done < <(jq -r '.items[].metadata.name' "$CI_RUN/results/controller/cancel-pods.json")
        pods_owned "$1" "$(cat "$CI_RUN/results/controller/cancel-pods.json")"
        kube delete job "$1" -n "$CI_NAMESPACE" --ignore-not-found --cascade=foreground --wait=false >&2
        while IFS= read -r name; do kube delete pod "$name" -n "$CI_NAMESPACE" --ignore-not-found --wait=false >&2; done < <(jq -r '.items[].metadata.name' "$CI_RUN/results/controller/cancel-pods.json")
    else
        ACACIA_CI_HOST_TIMEOUT=${ACACIA_CI_HOST_TIMEOUT:-30} engine stop --time 20 "$1" >&2
    fi
    flock -u 6
    ci status "$1"

# Wait for a terminal result, reconciling the machine's queue meanwhile.
# --follow streams logs; --timeout only stops watching.
[group("runs")]
wait run *args:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"; name=$1; shift
    follow=false; timeout=0; started=$SECONDS
    while (($#)); do
        case $1 in
            --follow) follow=true; shift ;;
            --timeout) [[ ${2:?} =~ ^[0-9]+$ ]] || die "invalid timeout"; timeout=$2; shift 2 ;;
            *) die "unknown wait option: $1" ;;
        esac
    done
    declare -A offsets=()
    while :; do
        ci _reconcile-pending
        state=$(ci status "$name")
        if $follow; then
            for path in "$CI_RUN"/results/*/*.log; do
                bytes=$(stat -c %s "$path")
                offset=${offsets[$path]:-0}
                if ((bytes > offset)); then
                    printf '[%s]\n' "${path#"$CI_RUN/results/"}" >&2
                    tail -c "+$((offset+1))" "$path" >&2
                    offsets[$path]=$bytes
                fi
            done
        fi
        if [[ $(jq -r .terminal <<<"$state") == true ]]; then
            result=$(ci collect "$name")
            printf '%s\n' "$result"
            [[ $(jq -r .outcome <<<"$result") == passed ]]
            exit
        fi
        ((timeout == 0 || SECONDS-started < timeout)) || die "client wait timed out; run continues until completion or explicit cancellation"
        sleep 1
    done

# Read retained workload logs, or use --follow to watch until completion.
[group("runs")]
logs run *args:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    if (($# > 1)); then ci wait "$@"; exit; fi
    config; run_dir "$1"
    for path in "$CI_RUN"/results/*/*.log; do printf '[%s]\n' "${path#"$CI_RUN/results/"}"; cat "$path"; done
