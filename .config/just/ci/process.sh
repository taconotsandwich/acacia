#!/usr/bin/env bash
# Process groups are owned by this attempt. Ignore zombies while waiting;
# namespace init (or the local harness) reaps them after their parent exits.
group_active() {
    ps -eo pgid=,stat= | awk -v group="$1" '$1 == group && $2 !~ /^Z/ {live=1} END {exit !live}'
}

stop_group() {
    local group=$1 end=$((SECONDS+${2:-1})) forced=false
    kill -TERM -- "-$group" 2>/dev/null || true
    while group_active "$group" && ((SECONDS < end)); do sleep 0.05; done
    if group_active "$group"; then
        forced=true
        kill -KILL -- "-$group" 2>/dev/null || true
    fi
    ! $forced
}
