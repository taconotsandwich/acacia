# Frozen with each input snapshot and invoked inside its isolated worker.
[private]
_worker:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    inputs=${ACACIA_INPUT:-/input}
    outputs=${ACACIA_RESULTS:-/results}
    workspace=${ACACIA_WORKSPACE:-/workspace}
    spec=$(cat "$inputs/spec.json")
    attempt=${ACACIA_ATTEMPT:-$(cat /proc/sys/kernel/random/uuid)}
    name_check "$attempt"
    directory=$outputs/$attempt
    mkdir -p "$outputs" "$workspace"
    mkdir "$directory"
    started=$(now)
    until=$((SECONDS + $(jq -r .deadline <<<"$spec")))
    outcome=infrastructure-failed
    error=null
    metrics='[]'
    disk_bytes=0
    child=
    monitor=
    interrupted=false
    root=$workspace/source
    trap 'interrupted=true; [[ -z $child ]] || kill -TERM -- "-$child" 2>/dev/null || true' TERM INT
    finish() {
        trap - EXIT
        if (($1 != 0)) && [[ $outcome == passed ]]; then outcome=infrastructure-failed; error='"worker bookkeeping failed"'; fi
        [[ -z $monitor ]] || { kill "$monitor" 2>/dev/null || true; wait "$monitor" 2>/dev/null || true; }
        [[ -z $child ]] || { kill -KILL -- "-$child" 2>/dev/null || true; wait "$child" 2>/dev/null || true; }
        if $interrupted; then outcome=cancelled; fi
        if [[ -f $directory/disk-exceeded ]]; then outcome=infrastructure-failed; error='"worker exceeded its disk budget"'; fi
        if [[ -r /sys/fs/cgroup/memory.events ]] && awk '$1 == "oom_kill" && $2 > 0 {found=1} END {exit !found}' /sys/fs/cgroup/memory.events; then
            outcome=infrastructure-failed
            error='"worker exceeded its memory limit"'
        fi
        artifacts=null
        if [[ -d $root ]]; then
            paths=$(jq -c '.artifacts // []' <<<"$spec")
            [[ ! -d $root/target/nextest ]] || paths=$(jq -c '. + ["target/nextest"]' <<<"$paths")
            if [[ -d $root/dotnet ]]; then
                while IFS= read -r -d '' path; do paths=$(jq -c --arg path "${path#"$root"/}" '. + [$path]' <<<"$paths"); done < <(find "$root/dotnet" -type d -name TestResults -print0)
            fi
            if [[ $paths != '[]' ]]; then
                if ! artifacts=$(ci _artifacts "$root" "$directory/artifacts.tar" "$(jq -r '.disk_mib * 1048576' <<<"$spec")" "$paths" 2>"$directory/artifacts.log"); then
                    artifacts=null; outcome=infrastructure-failed; error='"artifact collection failed"'
                elif [[ $(jq '.missing | length' <<<"$artifacts") != 0 && $outcome == passed ]]; then
                    outcome=infrastructure-failed; error='"required artifacts were not produced"'
                fi
            fi
        fi
        if command -v sccache >/dev/null; then
            timeout 10 sccache --show-stats --stats-format json >"$directory/sccache.json" 2>"$directory/sccache.log" || true
            timeout 10 sccache --stop-server >>"$directory/sccache.log" 2>&1 || true
        fi
        peak=null
        [[ ! -r /sys/fs/cgroup/memory.peak ]] || read -r peak </sys/fs/cgroup/memory.peak
        [[ ! -f $directory/disk-bytes ]] || read -r disk_bytes <"$directory/disk-bytes"
        jq -n --argjson spec "$spec" --arg attempt "$attempt" --arg outcome "$outcome" --argjson started "$started" --argjson finished "$(now)" \
            --argjson metrics "$metrics" --argjson error "$error" --argjson peak "$peak" --argjson disk "$disk_bytes" --argjson artifacts "$artifacts" \
            '{schema: 1, run: $spec.id, attempt: $attempt, source: $spec.source, image: $spec.image, outcome: $outcome, started: $started, finished: $finished,
              metrics: $metrics, error: $error, peak_memory_bytes: $peak, sampled_disk_bytes: $disk, artifacts: $artifacts}' | atomic "$directory/result.json"
        if [[ $outcome == passed ]]; then exit 0; else exit 1; fi
    }
    trap 'finish "$?"' EXIT
    jq -n --arg run "$(jq -r .id <<<"$spec")" --arg attempt "$attempt" --argjson started "$started" '{run: $run, attempt: $attempt, started: $started}' | atomic "$directory/started.json"
    [[ $(digest "$inputs/source.tar") == "$(jq -r .source.sha256 <<<"$spec")" ]] || die "source archive digest mismatch"
    tar -tf "$inputs/source.tar" >"$directory/archive-members"
    while IFS= read -r member; do
        [[ $member == source || $member == source/* ]] || die "unexpected archive member: $member"
        [[ /$member/ != */../* ]] || die "unsafe archive member: $member"
    done <"$directory/archive-members"
    rm "$directory/archive-members"
    tar -xf "$inputs/source.tar" -C "$workspace" --no-same-owner --no-same-permissions
    git config --global --add safe.directory "$root"
    cd "$root"
    execute() {
        local output=$1 errors=$2 beginning code reason=null remaining
        shift 2
        beginning=$(now)
        remaining=$((until - SECONDS))
        if $interrupted; then outcome=cancelled; return; fi
        if ((remaining <= 0)); then outcome=timed-out; return; fi
        # timeout owns a process group; cancellation and disk limits signal it.
        if [[ $errors == - ]]; then
            setsid timeout --kill-after=10 "$remaining" "$@" >"$output" 2>&1 &
        else
            setsid timeout --kill-after=10 "$remaining" "$@" >"$output" 2>"$errors" &
        fi
        child=$!
        (
            while kill -0 "$child" 2>/dev/null; do
                sleep 2
                usage=$(du -sx --block-size=1 "$workspace" "$HOME" /tmp /var/tmp 2>/dev/null | awk '{sum += $1} END {printf "%.0f", sum}')
                printf '%s\n' "$usage" >"$directory/disk-bytes"
                if ((usage > $(jq -r .disk_mib <<<"$spec") * 1048576)); then
                    touch "$directory/disk-exceeded"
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
        kill "$monitor" 2>/dev/null || true
        wait "$monitor" 2>/dev/null || true
        child=; monitor=
        metrics=$(jq -c --argjson command "$(jq -cn --args '$ARGS.positional' -- "$@")" --argjson start "$beginning" --argjson end "$(now)" --argjson code "$code" --argjson reason "$reason" \
            '. + [{command: $command, seconds: ($end-$start), exit_code: $code, reason: $reason}]' <<<"$metrics")
        if [[ $reason != null ]]; then outcome=$(jq -r . <<<"$reason"); elif ((code)); then outcome=failed; else outcome=passed; fi
    }
    mapfile -d '' -t command < <(jq -j '(.command // [])[] | ., "\u0000"' <<<"$spec")
    selection=()
    mapfile -d '' -t selection < <(jq -j '.tiers[], (.only[] | "--only", .) | ., "\u0000"' <<<"$spec")
    if ((${#command[@]} == 0)); then
        execute "$directory/plan.json" "$directory/plan.log" just plan "${selection[@]}" --json
        if [[ $outcome != passed ]]; then
            [[ $outcome == cancelled || $outcome == timed-out ]] || outcome=infrastructure-failed
            exit 1
        fi
        if ! jq -e '.steps | length > 0' "$directory/plan.json" >/dev/null; then outcome=infrastructure-failed; die "verification plan contains no steps"; fi
    fi
    for ((index=0; index<$(jq -r .iterations <<<"$spec"); index++)); do
        if ((${#command[@]})); then workload=("${command[@]}"); else workload=(just check "${selection[@]}" --jobs "$(jq -r .jobs <<<"$spec")" --log-dir "$directory/steps-$index"); fi
        execute "$directory/workload-$index.log" - "${workload[@]}"
        timeout 10 sccache --show-stats --stats-format json >"$directory/sccache-$index.json" 2>/dev/null || true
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
    tar -cf "$destination" -C "$root" --null --verbatim-files-from --no-recursion -T "$temporary/files"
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
