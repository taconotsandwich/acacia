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
    unpack_started=$started
    unpack_seconds=0
    plan_started=
    plan_seconds=0
    workload_started=
    workload_seconds=0
    artifacts_started=
    artifacts_seconds=0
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
    phase_elapsed() {
        jq -n --argjson a "$1" --argjson b "$2" '($b - $a) | if . < 0 then 0 else . end'
    }
    read_psi() {
        local file=/sys/fs/cgroup/$1.pressure
        if [[ ! -r $file ]]; then printf '\n'; return; fi
        awk '
            $1 == "some" { for (i = 2; i <= NF; i++) if (sub(/^total=/, "", $i)) some = $i }
            $1 == "full" { for (i = 2; i <= NF; i++) if (sub(/^total=/, "", $i)) full = $i }
            END {
                if (some != "") printf "%.0f %s\n", some, (full != "" ? sprintf("%.0f", full) : "null")
            }' "$file"
    }
    psi_cpu_start=$(read_psi cpu)
    psi_memory_start=$(read_psi memory)
    psi_io_start=$(read_psi io)
    cpu_accounting() {
        local usage quota period memory boot
        if [[ ! -r /sys/fs/cgroup/cpu.stat || ! -r /sys/fs/cgroup/cpu.max || ! -r /sys/fs/cgroup/memory.max ]]; then printf 'null\n'; return; fi
        usage=$(awk '$1 == "usage_usec" {print $2}' /sys/fs/cgroup/cpu.stat) || { printf 'null\n'; return; }
        if ! read -r quota period </sys/fs/cgroup/cpu.max || ! read -r memory </sys/fs/cgroup/memory.max || ! read -r boot </proc/sys/kernel/random/boot_id; then printf 'null\n'; return; fi
        jq -n --arg usage "$usage" --arg quota "$quota" --arg period "$period" --arg memory "$memory" --arg boot "$boot" --arg jobs "${CARGO_BUILD_JOBS:-}" \
            'try {usage_usec:($usage|tonumber),quota_usec:($quota|tonumber),period_usec:($period|tonumber),memory_max_bytes:($memory|tonumber),jobs:($jobs|tonumber),boot_id:$boot} catch null'
    }
    io_accounting() {
        if [[ ! -r /sys/fs/cgroup/io.stat ]]; then printf 'null\n'; return; fi
        local row rb wb ri wi
        row=$(awk '
            BEGIN { rb = 0; wb = 0; ri = 0; wi = 0 }
            {
                for (i = 2; i <= NF; i++) {
                    split($i, kv, "=")
                    if (kv[1] == "rbytes") rb += kv[2]
                    else if (kv[1] == "wbytes") wb += kv[2]
                    else if (kv[1] == "rios") ri += kv[2]
                    else if (kv[1] == "wios") wi += kv[2]
                }
            }
            END { printf "%.0f %.0f %.0f %.0f\n", rb, wb, ri, wi }' /sys/fs/cgroup/io.stat) || { printf 'null\n'; return; }
        read -r rb wb ri wi <<<"$row"
        jq -n --arg rb "$rb" --arg wb "$wb" --arg ri "$ri" --arg wi "$wi" \
            'try {rbytes:($rb|tonumber),wbytes:($wb|tonumber),rios:($ri|tonumber),wios:($wi|tonumber)} catch null'
    }
    psi_delta() {
        local resource=$1 start_line=$2 end_line s_some s_full e_some e_full
        end_line=$(read_psi "$resource")
        if [[ -z $start_line || -z $end_line ]]; then printf 'null\n'; return; fi
        read -r s_some s_full <<<"$start_line"
        read -r e_some e_full <<<"$end_line"
        jq -n --arg ss "$s_some" --arg sf "$s_full" --arg es "$e_some" --arg ef "$e_full" '
          try {
            some_total_usec: (($es | tonumber) - ($ss | tonumber) | if . < 0 then 0 else . end),
            full_total_usec: (if $sf == "null" or $ef == "null" then null else (($ef | tonumber) - ($sf | tonumber) | if . < 0 then 0 else . end) end)
          } catch null'
    }
    pressure_accounting() {
        local c m i
        c=$(psi_delta cpu "$psi_cpu_start")
        m=$(psi_delta memory "$psi_memory_start")
        i=$(psi_delta io "$psi_io_start")
        if [[ $c == null && $m == null && $i == null ]]; then
            printf 'null\n'
        else
            jq -n --argjson cpu "$c" --argjson memory "$m" --argjson io "$i" '{cpu:$cpu,memory:$memory,io:$io}'
        fi
    }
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
        finish_at=$(now)
        if [[ -n $unpack_started ]]; then unpack_seconds=$(phase_elapsed "$unpack_started" "$finish_at"); unpack_started=; fi
        if [[ -n $plan_started ]]; then plan_seconds=$(phase_elapsed "$plan_started" "$finish_at"); plan_started=; fi
        if [[ -n $workload_started ]]; then workload_seconds=$(phase_elapsed "$workload_started" "$finish_at"); workload_started=; fi
        artifacts_started=$(now)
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
        artifacts_seconds=$(phase_elapsed "$artifacts_started" "$(now)")
        artifacts_started=
        if command -v sccache >/dev/null; then
            timeout --foreground --kill-after=1 10 sccache --show-stats --stats-format json 2>/dev/null | capture_output "$directory/sccache.json" || true
            timeout --foreground --kill-after=1 10 sccache --stop-server 2>&1 | capture_output "$directory/sccache.log" || true
        fi
        peak=null
        [[ ! -r /sys/fs/cgroup/memory.peak ]] || read -r peak </sys/fs/cgroup/memory.peak
        disk_bytes=$(disk_usage)
        if ((disk_bytes + metadata_reserve > $(jq -r .disk_mib <<<"$spec") * 1048576)); then outcome=infrastructure-failed; error='"worker exceeded its disk budget"'; fi
        if [[ -f $output_control/exceeded ]] || (( $(du -sb "$directory" | cut -f1) + metadata_reserve > output_limit )); then output_failure; fi
        phases=$(jq -n --argjson u "$unpack_seconds" --argjson p "$plan_seconds" --argjson w "$workload_seconds" --argjson a "$artifacts_seconds" \
            '{unpack_seconds:$u,plan_seconds:$p,workload_seconds:$w,artifacts_seconds:$a}')
        jq -n --arg input_sha256 "${ACACIA_CONTRACT:?}" --argjson spec "$spec" --arg attempt "$attempt" --arg outcome "$outcome" --argjson started "$started" --argjson finished "$(now)" \
            --argjson metrics "$metrics" --argjson error "$error" --argjson peak "$peak" --argjson disk "$disk_bytes" --argjson artifacts "$artifacts" --argjson cpu "$(cpu_accounting)" \
            --argjson io "$(io_accounting)" --argjson pressure "$(pressure_accounting)" --argjson phases "$phases" \
            '{schema: 1, input_sha256:$input_sha256, run: $spec.id, attempt: $attempt, source: $spec.source, image: $spec.image, outcome: $outcome, started: $started, finished: $finished,
              metrics: $metrics, error: $error, peak_memory_bytes: $peak, sampled_disk_bytes: $disk, artifacts: $artifacts, cpu_accounting:$cpu, io_accounting:$io, pressure_accounting:$pressure, phases:$phases}' >"$output_control/result.json"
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
    unpack_seconds=$(phase_elapsed "$unpack_started" "$(now)")
    unpack_started=
    read_benchmark_status() {
        local code=$1 file=$2 token=$3
        if [[ ! -f $file || -L $file ]] || (( $(stat -c %s "$file") > 4096 )); then printf 'null\n'; return; fi
        jq -cs --arg token "$token" --argjson code "$code" --argjson schema "$CI_BENCH_STATUS_SCHEMA" '
          if length != 1 then null else .[0] |
            if .schema == $schema and .tool == "acacia-bench" and .token == $token and
              (($code == 3 and .status == "inconclusive" and (.action | IN("run","compare"))) or
               ($code == 0 and .status == "completed" and (.action | IN("run","compare","build","check","list","help"))) or
               ($code != 0 and $code != 3 and .status == "failed" and (.action | IN("run","compare","build","check","list","help"))))
            then {schema,tool,action,token,status} else null end end' "$file" 2>/dev/null || printf 'null\n'
    }
    execute() {
        local output=$1 errors=$2 beginning code reason=null remaining command_outcome forced=false drain_until
        local benchmark_directory benchmark_token benchmark=null
        shift 2
        beginning=$(now)
        remaining=$((until - SECONDS))
        if $interrupted; then outcome=cancelled; return; fi
        if ((remaining <= 0)); then outcome=timed-out; return; fi
        benchmark_directory=$(mktemp -d "$output_control/benchmark.XXXXXX")
        read -r benchmark_token </proc/sys/kernel/random/uuid
        # timeout owns a process group; cancellation and disk limits signal it.
        mkfifo "$output_control/stdout" "$output_control/stderr"
        setsid bash "$CI_RECIPES/worker-runtime" _capture-output "$output" "$output_control" "$log_limit" <"$output_control/stdout" &
        readers=("$!")
        printf '%s\n' "$!" >"$ACACIA_WORKER_CONTROL/group-stdout"
        if [[ $errors == - ]]; then
            setsid timeout --kill-after=10 "$remaining" env ACACIA_BENCH_STATUS_FILE="$benchmark_directory/status.json" ACACIA_BENCH_STATUS_TOKEN="$benchmark_token" "$@" >"$output_control/stdout" 2>&1 &
        else
            setsid bash "$CI_RECIPES/worker-runtime" _capture-output "$errors" "$output_control" "$log_limit" <"$output_control/stderr" &
            readers+=("$!")
            printf '%s\n' "$!" >"$ACACIA_WORKER_CONTROL/group-stderr"
            setsid timeout --kill-after=10 "$remaining" env ACACIA_BENCH_STATUS_FILE="$benchmark_directory/status.json" ACACIA_BENCH_STATUS_TOKEN="$benchmark_token" "$@" >"$output_control/stdout" 2>"$output_control/stderr" &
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
        benchmark=$(read_benchmark_status "$code" "$benchmark_directory/status.json" "$benchmark_token")
        rm -rf -- "$benchmark_directory"
        if [[ $reason != null ]]; then command_outcome=$(jq -r . <<<"$reason")
        elif ((code == 3)) && [[ $(jq -r '.status // ""' <<<"$benchmark") == inconclusive ]]; then
            command_outcome=passed
            printf 'ADVISORY: benchmark is INCONCLUSIVE; command execution completed with exit code 3.\n' | capture_output "$directory/benchmark-advisory.log" append
        elif ((code)); then command_outcome=failed
        else command_outcome=passed; fi
        # Publish the original command result before draining. The outer
        # watchdog can preserve it if finalization needs forced termination.
        metrics=$(jq -c --argjson command "$(jq -cn --args '$ARGS.positional' -- "$@")" --argjson start "$beginning" --argjson end "$(now)" --argjson code "$code" --argjson reason "$reason" --arg command_outcome "$command_outcome" \
            --argjson benchmark "$benchmark" --arg benchmark_token "$benchmark_token" \
            '. + [({command:$command,seconds:($end-$start),exit_code:$code,reason:$reason,command_outcome:$command_outcome} +
              if $benchmark == null then {} else {benchmark_status:$benchmark.status,benchmark:$benchmark,benchmark_token:$benchmark_token} +
                if $benchmark.status == "inconclusive" then {benchmark_advisory:"benchmark is INCONCLUSIVE; command execution completed"} else {} end end)]' <<<"$metrics")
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
    if jq -e '.android != null' <<<"$spec" >/dev/null; then
        execute "$directory/android-boot.log" - bash "$CI_RECIPES/worker-runtime" _android-wait
        if [[ $outcome != passed ]]; then
            [[ $outcome == cancelled || $outcome == timed-out ]] || outcome=infrastructure-failed
            exit 1
        fi
    fi
    mapfile -d '' -t command < <(jq -j '(.command // [])[] | ., "\u0000"' <<<"$spec")
    selection=()
    # A tier run checks the full engine profile: the push gate covers every package.
    mapfile -d '' -t selection < <(jq -j '.tiers[], (.skip_tiers[] | "--skip-tier", .), (.only[] | "--only", .),
        "--engine-profile", "full" | ., "\u0000"' <<<"$spec")
    if ((${#command[@]} == 0)); then
        plan_started=$(now)
        execute "$directory/plan.json" "$directory/plan.log" just plan "${selection[@]}" --json
        plan_seconds=$(phase_elapsed "$plan_started" "$(now)")
        plan_started=
        if [[ $outcome != passed ]]; then
            [[ $outcome == cancelled || $outcome == timed-out ]] || outcome=infrastructure-failed
            exit 1
        fi
        # A tier whose steps the skipped tiers' runs all cover has none left.
        if ! jq -e --argjson spec "$spec" '(.steps | length > 0) or $spec.skip_tiers != []' "$directory/plan.json" >/dev/null; then
            outcome=infrastructure-failed; die "verification plan contains no steps"
        fi
    fi
    workload_started=$(now)
    for ((index=0; index<$(jq -r .iterations <<<"$spec"); index++)); do
        # A worker's disk holds only what its tier still needs: each build
        # group's test executables go once the group's steps have ended.
        if ((${#command[@]})); then workload=("${command[@]}"); else workload=(just check "${selection[@]}" --log-dir "$scratch/steps-$index"); fi
        if jq -e '.android != null' <<<"$spec" >/dev/null; then workload+=(--keep-going); fi
        execute "$directory/workload-$index.log" - "${workload[@]}"
        if command -v sccache >/dev/null; then
            timeout --foreground --kill-after=1 10 sccache --show-stats --stats-format json 2>/dev/null | capture_output "$directory/sccache-$index.json" || true
        fi
        [[ $outcome == passed ]] || exit 1
    done
    workload_seconds=$(phase_elapsed "$workload_started" "$(now)")
    workload_started=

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
