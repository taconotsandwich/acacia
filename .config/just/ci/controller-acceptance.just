[private]
_verify-controller root backend prefix:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    engine_select
    export CI_CONTROLLER_ENGINE CI_CONTROLLER_KUBECTL
    CI_CONTROLLER_ENGINE=$(type -P "$engine"); CI_CONTROLLER_KUBECTL=$(type -P kubectl)
    mkdir "$temporary/bin"
    cat >"$temporary/bin/runtime" <<'SH'
    #!/usr/bin/env bash
    set -eu
    action=
    if [[ ${0##*/} != kubectl ]]; then
        real=$CI_CONTROLLER_ENGINE
        [[ $1 != logs ]] || action=logs
        [[ $1 != rm ]] || action=remove
    else
        real=$CI_CONTROLLER_KUBECTL
        for argument in "$@"; do case $argument in logs) action=logs ;; delete) action=remove ;; esac; done
    fi
    if [[ $action == logs && $CI_CONTROLLER_FAULT == logs || $action == remove && $CI_CONTROLLER_FAULT == *remove ]]; then
        [[ $CI_CONTROLLER_FAULT == before-remove ]] || "$real" "$@"
        trap '' TERM
        while :; do sleep 1; done
    fi
    exec "$real" "$@"
    SH
    chmod +x "$temporary/bin/runtime"
    ln -s runtime "$temporary/bin/$engine"
    ln -s runtime "$temporary/bin/kubectl"
    spec=$(ci _capture --root "$1" --backend "$2" --cache-prefix "$3" --cpus 1 --memory-mib 1024 --deadline 30 --command true)
    run=$(jq -r .id <<<"$spec")
    # Keep the normal coordinator from collecting this owned fixture first.
    exec 9>"$CI_STATE/runs/$run/.reconcile.lock"
    flock 9
    ci _launch "$run"
    until=$((SECONDS+120))
    while :; do
        result=$(ci _observe "$run")
        [[ $(jq -r .terminal <<<"$result") != true ]] || break
        ((SECONDS < until)) || die "controller fixture did not finish: $run"
        sleep 0.5
    done
    [[ $(jq -r .outcome <<<"$result") == passed ]] || die "controller fixture failed: $result"
    start=$SECONDS
    PATH="$temporary/bin:$PATH" CI_CONTROLLER_FAULT=logs ACACIA_CI_HOST_TIMEOUT=10 ci collect "$run" >"$temporary/result"
    ((SECONDS-start < 45)) || die 'host log collection was not bounded'
    [[ $(jq -r .outcome "$temporary/result") == passed ]] || die "optional diagnostics changed valid worker evidence: $(cat "$temporary/result")"
    operations=("$CI_STATE/runs/$run/results/controller/"*.operation.json)
    jq -e -s 'any(.[]; .complete==false and .exit_code!=0)' "${operations[@]}" >/dev/null || die 'diagnostic interruption was not retained'
    if PATH="$temporary/bin:$PATH" CI_CONTROLLER_FAULT=before-remove ACACIA_CI_HOST_TIMEOUT=10 ci cleanup "$run" >"$temporary/removal" 2>&1; then die 'uncertain removal released capacity'; fi
    [[ ! -f $CI_STATE/runs/$run/cleaned.json ]] || die 'uncertain removal was marked cleaned'
    PATH="$temporary/bin:$PATH" CI_CONTROLLER_FAULT=after-remove ACACIA_CI_HOST_TIMEOUT=10 ci cleanup "$run" >"$temporary/removal" 2>&1 || true
    ci cleanup "$run" >/dev/null
    printf '["%s"]\n' "$run"

[private]
_verify-orphan root prefix:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    spec=$(ci _capture --root "$1" --backend kubernetes --cache-prefix "$2" --cpus 1 --memory-mib 1024 --deadline 30 --command true)
    run=$(jq -r .id <<<"$spec")
    exec 9>"$CI_STATE/runs/$run/.reconcile.lock"
    flock 9
    ci _launch "$run"
    until=$((SECONDS+120))
    until [[ $(ci _observe "$run" | jq -r .terminal) == true ]]; do ((SECONDS < until)) || die 'orphan fixture did not finish'; sleep 0.5; done
    kube delete job "$run" -n "$CI_NAMESPACE" --cascade=orphan --wait=true --timeout=30s >&2
    state=$(ci _observe "$run")
    jq -e '.terminal and .outcome=="infrastructure-failed" and (.runtime.pods.items|length)>0' <<<"$state" >/dev/null || die 'terminal orphan did not settle'
    ci cancel "$run" >/dev/null
    ci collect "$run" >/dev/null
    ci cleanup "$run" >/dev/null
    printf '["%s"]\n' "$run"
