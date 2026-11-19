[private]
_test-orphans:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    source "$CI_RECIPES/fixture.sh"
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    export ACACIA_CI_STATE=$temporary/state CI_ORPHAN_FIXTURE=$temporary
    CI_STATE=$ACACIA_CI_STATE
    mkdir -p "$temporary/bin" "$CI_STATE/runs/worker/input" "$CI_STATE/runs/worker/results"
    jq -n '{owner:"fixture",cluster:"fixture",namespace:"fixture",kubeconfig:"fixture",workers:1,worker_cpus:1,worker_memory_mib:1024,worker_disk_mib:1024}' >"$CI_STATE/config.json"
    jq -n '{id:"worker",backend:"kubernetes"}' >"$CI_STATE/runs/worker/input/spec.json"
    fixture_input worker kubernetes
    printf '{}\n' >"$CI_STATE/runs/worker/submitted.json"
    cat >"$temporary/bin/kubectl" <<'SH'
    #!/usr/bin/env bash
    set -eu
    while [[ $1 == --* ]]; do case $1 in --kubeconfig|--context) shift 2 ;; *) shift ;; esac; done
    case "$1 $2" in
        'get job') [[ ! -f $CI_ORPHAN_FIXTURE/api-error ]] ;;
        'get pods') cat "$CI_ORPHAN_FIXTURE/pods" ;;
        'get events') echo '{"items":[]}' ;;
        'delete pod') echo '{"items":[]}' >"$CI_ORPHAN_FIXTURE/pods" ;;
        'delete job'|'logs pod') : ;;
        *) exit 1 ;;
    esac
    SH
    chmod +x "$temporary/bin/kubectl"
    export PATH="$temporary/bin:$PATH"
    for phase in Running Pending Terminating Succeeded Failed; do
        jq -n --arg phase "$phase" '{items:[{metadata:{name:"pod",uid:"attempt",labels:{"acacia.ci.owner":"fixture","acacia.ci.run":"worker"}},status:{phase:$phase}}]} | if $phase == "Terminating" then .items[0].status.phase="Running" | .items[0].metadata.deletionTimestamp="2026-10-15T00:00:00Z" else . end' >"$temporary/pods"
        state=$(ci _observe worker)
        expected=false; [[ $phase != Succeeded && $phase != Failed ]] || expected=true
        jq -e --argjson expected "$expected" '.terminal == $expected and .outcome != "passed"' <<<"$state" >/dev/null
    done
    touch "$temporary/api-error"
    if ci _observe worker >"$temporary/read.out" 2>&1; then die 'API failure became confirmed absence'; fi
    rm "$temporary/api-error"
    printf '{}\n' >"$CI_STATE/runs/worker/cancelled.json"
    ci collect worker >"$temporary/result"
    jq -e '.terminal and .outcome == "cancelled"' "$temporary/result" >/dev/null
    ci cleanup worker >/dev/null
    jq -e '.items|length==0' "$temporary/pods" >/dev/null
    test -f "$CI_STATE/runs/worker/cleaned.json"
