#!/usr/bin/env bash
# All durable worker streams share a byte reservation, including copied step
# logs. Reserve before writing; draining an over-limit pipe never grows state.
output_init() {
    output_limit=$(( $(jq -r '.output_mib // 64' <<<"$spec") * 1048576 ))
    metadata_reserve=262144
    log_limit=$(( (output_limit - metadata_reserve) / 2 ))
    output_control=$workspace/.ci-output-control
    scratch=${ACACIA_OUTPUT:-$workspace/.ci-output}
    mkdir -p "$output_control" "$scratch"
    printf '0\n' >"$output_control/bytes"
}

capture_output() (
    destination=$1
    temporary=$(mktemp "$output_control/chunk.XXXXXX")
    trap 'rm -f "$temporary"' EXIT
    exec 5>"$output_control/lock"
    mkdir -p "${destination%/*}"
    flock 5
    read -r used <"$output_control/bytes"
    if [[ ${2:-} == append && -f $destination ]]; then :
    elif ((used + 4096 <= log_limit)); then
        used=$((used+4096))
        printf '%s\n' "$used" >"$output_control/bytes"
        : >"$destination"
    else
        touch "$output_control/exceeded"
    fi
    flock -u 5
    while :; do
        dd bs=65536 count=1 status=none >"$temporary"
        count=$(stat -c %s "$temporary")
        ((count)) || break
        flock 5
        read -r used <"$output_control/bytes"
        remaining=$((log_limit-used))
        take=$count
        ((take <= remaining)) || take=$remaining
        printf '%s\n' "$((used+take))" >"$output_control/bytes"
        if ((take)); then head -c "$take" "$temporary" >>"$destination"; fi
        if ((take < count)); then touch "$output_control/exceeded"; fi
        flock -u 5
        if [[ -f $output_control/exceeded ]]; then cat >/dev/null; break; fi
    done
)

disk_usage() {
    # du deduplicates inode visits when the test harness nests these paths.
    local extra
    IFS=: read -r -a extra <<<"${ACACIA_EXTRA_DISK_PATHS:-$HOME:/tmp:/var/tmp}"
    du -scx --block-size=1 "$workspace" "${extra[@]}" "$outputs" "$scratch" 2>/dev/null |
        tail -n 1 | awk '{print $1}'
}

retain_step_logs() {
    local path destination copied size
    while IFS= read -r -d '' path; do
        [[ ! -f $output_control/exceeded ]] || break
        if [[ -L $path ]]; then touch "$output_control/exceeded"; continue; fi
        [[ -f $path ]] || continue
        destination=$directory/${path#"$scratch"/}
        copied=0
        [[ ! -f $destination ]] || copied=$(stat -c %s "$destination")
        size=$(stat -c %s "$path")
        if ((size < copied)); then touch "$output_control/exceeded"; break; fi
        dd if="$path" iflag=skip_bytes,count_bytes skip="$copied" count="$((size-copied))" status=none | capture_output "$destination" append || touch "$output_control/exceeded"
    done < <(find "$scratch" -mindepth 1 -print0 | sort -z)
}

output_failure() {
    outcome=infrastructure-failed
    error='"worker output exceeded its reserved budget; logs were truncated"'
    jq -n --argjson limit "$output_limit" '{reason:"output-budget-exceeded",limit_bytes:$limit,truncated:true}' | atomic "$directory/output-overflow.json"
}
