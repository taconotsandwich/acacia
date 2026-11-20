# Frozen with each input snapshot and invoked inside its isolated worker.
[private]
_worker-attempt:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    source "$ACACIA_CI_RECIPES/output.sh"
    source "$ACACIA_CI_RECIPES/process.sh"
    inputs=${ACACIA_INPUT:-/input}
    outputs=${ACACIA_RESULTS:-/results}
    workspace=${ACACIA_WORKSPACE:-/workspace}
    spec=$(cat "$inputs/spec.json")
    attempt=${ACACIA_ATTEMPT:-$(cat /proc/sys/kernel/random/uuid)}
    name_check "$attempt"
    directory=$outputs/$attempt
    mkdir -p "$outputs" "$workspace"
    mkdir "$directory"
    output_init
    started=$(now)
    until=$((SECONDS + $(jq -r .deadline <<<"$spec")))
    outcome=infrastructure-failed
    error=null
    metrics='[]'
    disk_bytes=0
    child=
    monitor=
    readers=()
    interrupted=false
    root=$workspace/source
    trap 'interrupted=true; [[ -z $child ]] || kill -TERM -- "-$child" 2>/dev/null || true' TERM INT
    finish() {
        trap - EXIT
        if (($1 != 0)) && [[ $outcome == passed ]]; then outcome=infrastructure-failed; error='"worker bookkeeping failed"'; fi
        [[ -z $monitor ]] || { kill "$monitor" 2>/dev/null || true; wait "$monitor" 2>/dev/null || true; }
        [[ -z $child ]] || { kill -KILL -- "-$child" 2>/dev/null || true; wait "$child" 2>/dev/null || true; }
        for reader in "${readers[@]}"; do stop_group "$reader" 0 || true; wait "$reader" 2>/dev/null || true; done
        if $interrupted; then outcome=cancelled; fi
        if [[ -f $directory/disk-exceeded ]]; then outcome=infrastructure-failed; error='"worker exceeded its disk budget"'; fi
        if [[ -r /sys/fs/cgroup/memory.events ]] && awk '$1 == "oom_kill" && $2 > 0 {found=1} END {exit !found}' /sys/fs/cgroup/memory.events; then
            outcome=infrastructure-failed
            error='"worker exceeded its memory limit"'
        fi
        artifacts=null
        retain_step_logs
        # Reserve the archive's actual on-disk bytes, in addition to the
        # source artifacts already charged to the workspace budget.
        disk_bytes=$(disk_usage)
        read -r logged_bytes <"$output_control/bytes"
        archive_limit=$((output_limit - metadata_reserve - log_limit))
        disk_remaining=$(( $(jq -r .disk_mib <<<"$spec") * 1048576 - disk_bytes - metadata_reserve - log_limit + logged_bytes ))
        ((archive_limit <= disk_remaining)) || archive_limit=$disk_remaining
        if [[ -d $root ]]; then
            paths=$(jq -c '.artifacts // []' <<<"$spec")
            [[ ! -d $root/target/nextest ]] || paths=$(jq -c '. + ["target/nextest"]' <<<"$paths")
            if [[ -d $root/dotnet ]]; then
                while IFS= read -r -d '' path; do paths=$(jq -c --arg path "${path#"$root"/}" '. + [$path]' <<<"$paths"); done < <(find "$root/dotnet" -type d -name TestResults -print0)
            fi
            if [[ $paths != '[]' ]]; then
                if ((archive_limit <= 0)) || ! artifacts=$(bash "$CI_RECIPES/worker-runtime" _artifacts "$root" "$directory/artifacts.tar" "$archive_limit" "$paths" 2> >(capture_output "$directory/artifacts.log")); then
                    artifacts=null; outcome=infrastructure-failed; error='"artifact collection failed"'
                elif [[ $(jq '.missing | length' <<<"$artifacts") != 0 && $outcome == passed ]]; then
                    outcome=infrastructure-failed; error='"required artifacts were not produced"'
                fi
            fi
        fi
        if command -v sccache >/dev/null; then
            timeout --foreground --kill-after=1 10 sccache --show-stats --stats-format json 2>/dev/null | capture_output "$directory/sccache.json" || true
            timeout --foreground --kill-after=1 10 sccache --stop-server 2>&1 | capture_output "$directory/sccache.log" || true
        fi
        peak=null
        [[ ! -r /sys/fs/cgroup/memory.peak ]] || read -r peak </sys/fs/cgroup/memory.peak
        disk_bytes=$(disk_usage)
        if ((disk_bytes + metadata_reserve > $(jq -r .disk_mib <<<"$spec") * 1048576)); then outcome=infrastructure-failed; error='"worker exceeded its disk budget"'; fi
        if [[ -f $output_control/exceeded ]] || (( $(du -sb "$directory" | cut -f1) + metadata_reserve > output_limit )); then output_failure; fi
        jq -n --arg input_sha256 "${ACACIA_CONTRACT:?}" --argjson spec "$spec" --arg attempt "$attempt" --arg outcome "$outcome" --argjson started "$started" --argjson finished "$(now)" \
            --argjson metrics "$metrics" --argjson error "$error" --argjson peak "$peak" --argjson disk "$disk_bytes" --argjson artifacts "$artifacts" \
            '{schema: 1, input_sha256:$input_sha256, run: $spec.id, attempt: $attempt, source: $spec.source, image: $spec.image, outcome: $outcome, started: $started, finished: $finished,
              metrics: $metrics, error: $error, peak_memory_bytes: $peak, sampled_disk_bytes: $disk, artifacts: $artifacts}' >"$output_control/result.json"
        if (( $(stat -c %s "$output_control/result.json") > metadata_reserve / 2 )); then
            jq '.metrics=[] | .outcome="infrastructure-failed" | .error="result metadata exceeded its reservation"' "$output_control/result.json" >"$output_control/small.json"
            mv "$output_control/small.json" "$output_control/result.json"
            outcome=infrastructure-failed
        fi
        atomic "$directory/result.json" <"$output_control/result.json"
        if [[ $outcome == passed ]]; then exit 0; else exit 1; fi
    }
    trap 'finish "$?"' EXIT
    jq -n --arg input_sha256 "${ACACIA_CONTRACT:?}" --arg run "$(jq -r .id <<<"$spec")" --arg attempt "$attempt" --argjson started "$started" '{schema:1,input_sha256:$input_sha256,run:$run,attempt:$attempt,started:$started}' | atomic "$directory/started.json"
    source "$CI_RECIPES/inputs.sh"
    input_check "$inputs" "$ACACIA_CONTRACT" || die "captured input contract is invalid"
    [[ $(digest "$inputs/source.tar") == "$(jq -r .source.sha256 <<<"$spec")" ]] || die "source archive digest mismatch"
    tar -tf "$inputs/source.tar" >"$output_control/archive-members"
    while IFS= read -r member; do
        [[ $member == source || $member == source/* ]] || die "unexpected archive member: $member"
        [[ /$member/ != */../* ]] || die "unsafe archive member: $member"
    done <"$output_control/archive-members"
    rm "$output_control/archive-members"
    tar -xf "$inputs/source.tar" -C "$workspace" --no-same-owner --no-same-permissions
    if jq -e '.artifacts_from != null' <<<"$spec" >/dev/null; then
        export ACACIA_ARTIFACTS=$workspace/artifacts
        extract_artifacts "$inputs" "$ACACIA_ARTIFACTS"
    fi
    if ! jq -e '.tiers == ["ui"]' <<<"$spec" >/dev/null; then
        git config --global --add safe.directory "$root"
    fi
    cd "$root"
    execute() {
        local output=$1 errors=$2 beginning code reason=null remaining command_outcome forced=false drain_until
        shift 2
        beginning=$(now)
        remaining=$((until - SECONDS))
        if $interrupted; then outcome=cancelled; return; fi
        if ((remaining <= 0)); then outcome=timed-out; return; fi
        # timeout owns a process group; cancellation and disk limits signal it.
        mkfifo "$output_control/stdout" "$output_control/stderr"
        setsid bash "$CI_RECIPES/worker-runtime" _capture-output "$output" "$output_control" "$log_limit" <"$output_control/stdout" &
        readers=("$!")
        printf '%s\n' "$!" >"$ACACIA_WORKER_CONTROL/group-stdout"
        if [[ $errors == - ]]; then
            setsid timeout --kill-after=10 "$remaining" "$@" >"$output_control/stdout" 2>&1 &
        else
            setsid bash "$CI_RECIPES/worker-runtime" _capture-output "$errors" "$output_control" "$log_limit" <"$output_control/stderr" &
            readers+=("$!")
            printf '%s\n' "$!" >"$ACACIA_WORKER_CONTROL/group-stderr"
            setsid timeout --kill-after=10 "$remaining" "$@" >"$output_control/stdout" 2>"$output_control/stderr" &
        fi
        child=$!
        printf '%s\n' "$child" >"$ACACIA_WORKER_CONTROL/group-command"
        (
            trap 'exit 0' TERM INT
            while kill -0 "$child" 2>/dev/null; do
                sleep 2
                retain_step_logs
                usage=$(disk_usage)
                printf '%s\n' "$usage" >"$output_control/disk-bytes"
                if ((usage > $(jq -r .disk_mib <<<"$spec") * 1048576)) || [[ -f $output_control/exceeded ]]; then
                    ((usage <= $(jq -r .disk_mib <<<"$spec") * 1048576)) || touch "$directory/disk-exceeded"
                    kill -TERM -- "-$child" 2>/dev/null || true
                    sleep 10
                    kill -KILL -- "-$child" 2>/dev/null || true
                    break
                fi
            done
        ) &
        monitor=$!
        code=0
        wait "$child" || code=$?
        if $interrupted; then
            # wait can return on a trapped signal before the child has exited.
            wait "$child" 2>/dev/null || true
            reason='"cancelled"'
        elif [[ -f $directory/disk-exceeded ]]; then reason='"infrastructure-failed"'
        elif ((SECONDS >= until && (code == 124 || code == 137))); then reason='"timed-out"'; fi
        if [[ $reason != null ]]; then command_outcome=$(jq -r . <<<"$reason"); elif ((code)); then command_outcome=failed; else command_outcome=passed; fi
        # Publish the original command result before draining. The outer
        # watchdog can preserve it if finalization needs forced termination.
        metrics=$(jq -c --argjson command "$(jq -cn --args '$ARGS.positional' -- "$@")" --argjson start "$beginning" --argjson end "$(now)" --argjson code "$code" --argjson reason "$reason" --arg command_outcome "$command_outcome" \
            '. + [{command:$command,seconds:($end-$start),exit_code:$code,reason:$reason,command_outcome:$command_outcome}]' <<<"$metrics")
        printf '%s\n' "$metrics" | atomic "$ACACIA_WORKER_CONTROL/metrics.json"
        stop_group "$child" 1 || forced=true
        drain_until=$((SECONDS+1))
        for reader in "${readers[@]}"; do
            while group_active "$reader" && ((SECONDS < drain_until && SECONDS < until)); do sleep 0.05; done
            if group_active "$reader"; then forced=true; stop_group "$reader" 0 || true; fi
        done
        for reader in "${readers[@]}"; do wait "$reader" || forced=true; done
        readers=()
        kill "$monitor" 2>/dev/null || true
        wait "$monitor" 2>/dev/null || true
        rm -f "$output_control/stdout" "$output_control/stderr"
        rm -f "$ACACIA_WORKER_CONTROL"/group-*
        child=; monitor=
        if ((SECONDS >= until)); then reason='"timed-out"'; elif $forced; then reason='"infrastructure-failed"'; fi
        metrics=$(jq -c --argjson forced "$forced" --argjson end "$(now)" --argjson start "$beginning" --argjson reason "$reason" '. [-1] += {seconds:($end-$start),reason:$reason,cleanup_forced:$forced}' <<<"$metrics")
        printf '%s\n' "$metrics" | atomic "$ACACIA_WORKER_CONTROL/metrics.json"
        if [[ $command_outcome == failed ]]; then outcome=failed
        elif [[ $reason != null ]]; then outcome=$(jq -r . <<<"$reason")
        else outcome=$command_outcome; fi
        [[ ! -f $output_control/exceeded ]] || output_failure
        if $forced; then
            error='"worker descendants or output readers required forced cleanup"'
            [[ $command_outcome != failed ]] || outcome=failed
        fi
    }
    # One sccache server serves every command, started before them as containers/fedora/session
    # starts it. Otherwise the first compile of a step starts it inside that step, where the step
    # runner kills it, and a project build refuses to finish while it is still running.
    if command -v sccache >/dev/null && ! timeout --foreground --kill-after=1 30 sccache --start-server >/dev/null 2>&1; then
        outcome=infrastructure-failed; die "the sccache server did not start"
    fi
    mapfile -d '' -t command < <(jq -j '(.command // [])[] | ., "\u0000"' <<<"$spec")
    selection=()
    mapfile -d '' -t selection < <(jq -j '.tiers[], (.skip_tiers[] | "--skip-tier", .), (.only[] | "--only", .) | ., "\u0000"' <<<"$spec")
    if ((${#command[@]} == 0)); then
        execute "$directory/plan.json" "$directory/plan.log" just plan "${selection[@]}" --json
        if [[ $outcome != passed ]]; then
            [[ $outcome == cancelled || $outcome == timed-out ]] || outcome=infrastructure-failed
            exit 1
        fi
        # A tier whose steps the skipped tiers' runs all cover has none left.
        if ! jq -e --argjson spec "$spec" '(.steps | length > 0) or $spec.skip_tiers != []' "$directory/plan.json" >/dev/null; then
            outcome=infrastructure-failed; die "verification plan contains no steps"
        fi
    fi
    for ((index=0; index<$(jq -r .iterations <<<"$spec"); index++)); do
        # A worker's disk holds only what its tier still needs: each build
        # group's test executables go once the group's steps have ended.
        if ((${#command[@]})); then workload=("${command[@]}"); else workload=(just check "${selection[@]}" --free-builds --log-dir "$scratch/steps-$index"); fi
        execute "$directory/workload-$index.log" - "${workload[@]}"
        if command -v sccache >/dev/null; then
            timeout --foreground --kill-after=1 10 sccache --show-stats --stats-format json 2>/dev/null | capture_output "$directory/sccache-$index.json" || true
        fi
        [[ $outcome == passed ]] || exit 1
    done

[private]
_artifacts root destination limit paths:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    root=$(realpath "$1"); destination=$2; limit=$3; paths=$4
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    missing='[]'
    while IFS= read -r -d '' path; do
        relative_check "$path"
        inside "$root" "$root/$path"
        if [[ ! -e $root/$path && ! -L $root/$path ]]; then missing=$(jq -c --arg path "$path" '. + [$path]' <<<"$missing"); continue; fi
        [[ ! -L $root/$path ]] || die "artifact symlinks are not retained: $path"
        find "$root/$path" -print0
    done < <(jq -j 'unique[] | ., "\u0000"' <<<"$paths") >"$temporary/entries"
    sort -zu "$temporary/entries" >"$temporary/sorted"
    size=0
    while IFS= read -r -d '' entry; do
        [[ ! -L $entry ]] || die "artifact symlinks are not retained: $entry"
        [[ -f $entry ]] || continue
        size=$((size + $(stat -c %s -- "$entry")))
        ((size <= limit)) || die "artifacts exceed the disk budget"
        printf '%s\0' "${entry#"$root"/}"
    done <"$temporary/sorted" >"$temporary/files"
    # Bound the archive stream itself: headers, padding and files growing
    # during collection must fit the reservation too.
    if ! tar -cf - -C "$root" --null --verbatim-files-from --no-recursion -T "$temporary/files" | {
        head -c "$limit" >"$destination"
        extra=$(dd bs=1 count=1 status=none | wc -c)
        if ((extra)); then cat >/dev/null; exit 1; fi
    }; then rm -f "$destination"; die "artifact archive exceeds its storage reservation"; fi
    jq -n --arg path "${destination##*/}" --arg sha256 "$(digest "$destination")" --argjson bytes "$(stat -c %s "$destination")" --argjson missing "$missing" '{path: $path, sha256: $sha256, bytes: $bytes, missing: $missing}'

[private]
_stage-probe pod service:
    #!/usr/bin/env bash
    set -euo pipefail
    status() { curl --silent --output /dev/null --max-time 3 --write-out '%{http_code}' --request "${2:-GET}" "$1" || true; }
    expect() {
        local deadline=$((SECONDS + 60))
        until [[ $(status "$1") == "$2" ]]; do
            ((SECONDS < deadline)) || { printf 'endpoint failed: %s expected %s\n' "$1" "$2" >&2; return 1; }
            sleep 0.5
        done
        printf 'verified %s: %s\n' "$1" "$2"
    }
    expect "$1/health/live" 200
    expect "$1/health/ready" 503
    [[ $(status "$1/control/ready" POST) == 202 ]]
    expect "$1/health/ready" 200
    expect "$2/health/ready" 200
    expect "$2/health/live" 200
    expect "$2/metrics" 200
