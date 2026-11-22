[private]
_test-controller:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    source "$CI_RECIPES/fixture.sh"
    temporary=$(mktemp -d)
    export ACACIA_CI_STATE=$temporary/state CI_CONTROL_FIXTURE=$temporary/runtime ACACIA_CI_HOST_TIMEOUT=2
    CI_STATE=$ACACIA_CI_STATE
    cleanup() {
        exec 7>&-
        [[ ! -d $CI_CONTROL_FIXTURE/queued ]] || touch "$CI_CONTROL_FIXTURE/queued/release"
        touch "$CI_STATE/.coordinator-stop"
        flock -w 15 "$CI_STATE/.coordinator.lock" true || true
        for path in "$CI_CONTROL_FIXTURE"/*/pid; do kill -KILL "$(cat "$path")" 2>/dev/null || true; done
        rm -rf "$temporary"
    }
    trap cleanup EXIT
    mkdir -p "$temporary/bin" "$CI_STATE" "$CI_CONTROL_FIXTURE"
    atomic "$CI_STATE/config.json" jq -n '{owner:"fixture",cluster:"fixture",namespace:"fixture",kubeconfig:"fixture",workers:4,worker_cpus:1,worker_memory_mib:1024,worker_disk_mib:1024}'
    cat >"$temporary/bin/engine-stub" <<'SH'
    #!/usr/bin/env bash
    set -eu
    listing=false
    if [[ "$1 $2" == 'container ls' ]]; then listing=true; name=${5#name=}; else name=${*: -1}; fi
    directory=$CI_CONTROL_FIXTURE/$name
    if [[ ! -d $directory ]]; then $listing; exit; fi
    mode=$(cat "$directory/mode")
    case "$1 $2" in
        'container ls')
            if [[ $mode == lock ]]; then
                if mkdir "$directory/first" 2>/dev/null; then
                    touch "$directory/entered"
                    until [[ -f $directory/release ]]; do sleep 0.02; done
                fi
                exit 0
            fi
            [[ -f $directory/removed ]] || printf '%s\n' "$name" ;;
        'container inspect') jq -n '[{Id:"container-fixture",Config:{Env:["ACACIA_ATTEMPT=attempt"],Labels:{"acacia.ci.owner":"fixture"}},State:{Status:"exited",Running:false,ExitCode:0}}]' ;;
        *)
            if [[ $1 == logs && $mode == logs || $1 == rm && $mode == remove ]]; then
                echo $$ >"$directory/pid"
                touch "$directory/entered"
                trap '' TERM
                while :; do sleep 1; done
            fi
            [[ $1 != rm ]] || touch "$directory/removed"
            ;;
    esac
    SH
    engine_stub "$temporary/bin/engine-stub"
    export PATH="$temporary/bin:$PATH"
    check() { "$@" >/dev/null || die "controller assertion failed: $*"; }
    printf '#!/usr/bin/env bash\nexit 1\n' >"$temporary/bin/kind"
    chmod +x "$temporary/bin/kind"
    if ACACIA_KIND= ACACIA_CI_STATE="$temporary/fresh" ci up >"$temporary/up.out" 2>&1; then die 'fixture cluster creation unexpectedly passed'; fi
    check jq -e --arg kind "$temporary/bin/kind" '.kind==$kind' "$temporary/fresh/config.json"
    fixture() {
        mkdir -p "$CI_STATE/runs/$1/input" "$CI_STATE/runs/$1/results/attempt" "$CI_CONTROL_FIXTURE/$1"
        jq -n --arg id "$1" '{id:$id,backend:"container",cpus:1,memory_mib:1024}' >"$CI_STATE/runs/$1/input/spec.json"
        fixture_input "$1" container
        fixture_result "$1"
        printf '{}\n' >"$CI_STATE/runs/$1/submitted.json"
        printf '%s\n' "$2" >"$CI_CONTROL_FIXTURE/$1/mode"
    }
    fixture a-stalled logs
    fixture b-normal normal
    # Keep one collector blocked until the independent run finishes. A
    # serialized coordinator cannot pass by outlasting the log timeout.
    exec 7>"$CI_STATE/runs/a-stalled/.collect.lock"
    flock 7
    ci _start
    until [[ -f $CI_STATE/coordinator.json ]]; do sleep 0.05; done
    coordinator=$(jq -r .pid "$CI_STATE/coordinator.json")
    until [[ -f $CI_STATE/runs/b-normal/cleaned.json ]]; do
        kill -0 "$coordinator" 2>/dev/null || die 'coordinator exited before cleaning the independent run'
        sleep 0.05
    done
    check test ! -f "$CI_STATE/runs/a-stalled/cleaned.json"
    flock -u 7
    exec 7>&-
    until [[ -f $CI_STATE/runs/a-stalled/cleaned.json ]]; do
        kill -0 "$coordinator" 2>/dev/null || die 'coordinator exited before the log timeout settled'
        sleep 0.05
    done
    check test -f "$CI_CONTROL_FIXTURE/a-stalled/entered"
    check jq -e '.complete == false and .exit_code != 0' "$CI_STATE/runs/a-stalled/results/controller/container.log.operation.json"
    touch "$CI_STATE/.coordinator-stop"
    flock -w 10 "$CI_STATE/.coordinator.lock" true
    fixture removing normal
    ci collect removing >/dev/null
    printf 'remove\n' >"$CI_CONTROL_FIXTURE/removing/mode"
    if ci cleanup removing >"$temporary/removal.out" 2>&1; then die 'uncertain removal released its reservation'; fi
    check test ! -e "$CI_STATE/runs/removing/cleaned.json"
    check jq -e '.exit_code != 0' "$CI_STATE/runs/removing/removal.json"
    for name in a-stalled removing; do
        state=$(ps -o stat= -p "$(cat "$CI_CONTROL_FIXTURE/$name/pid")") || true
        [[ -z $state || $state == Z* ]] || die 'timed-out host operation survived supervision'
    done
    printf 'normal\n' >"$CI_CONTROL_FIXTURE/removing/mode"
    ci cleanup removing >/dev/null
    fixture queued lock
    rm "$CI_STATE/runs/queued/submitted.json"
    rm -rf "$CI_STATE/runs/queued/results/attempt"
    # Keep this observation gated until shutdown has released admission.
    ACACIA_HOST_SUPERVISED=1 ci _launch queued &
    launcher=$!
    until [[ -f $CI_CONTROL_FIXTURE/queued/entered ]]; do
        kill -0 "$launcher" 2>/dev/null || die 'launch exited before reaching observation'
        sleep 0.02
    done
    ci cancel queued >/dev/null
    ci down >"$temporary/down.out" 2>"$temporary/down.err" &
    shutdown=$!
    until [[ -f $CI_STATE/draining.json ]]; do
        kill -0 "$shutdown" 2>/dev/null || die 'shutdown exited before publishing draining'
        sleep 0.02
    done
    # Shutdown drops admission just after it publishes draining. The launch
    # stays stalled until released below, so a shutdown that held admission
    # while it waits on the launch would hold it past any wait here.
    check flock "$CI_STATE/.admission.lock" true
    touch "$CI_CONTROL_FIXTURE/queued/release"
    wait "$launcher"
    wait "$shutdown"
    check test -f "$CI_STATE/runs/queued/cleaned.json"
    check test "$(ci _available new-run 1 1024)" = false
    ci _start
    check test -f "$CI_STATE/.coordinator-stop"
    # A detached writer must not retain the host command's stdout pipe.
    mkdir "$CI_CONTROL_FIXTURE/detached"
    code=0
    value=$(host bash -c 'setsid bash -c '\''trap "" TERM; echo $$ > "$CI_CONTROL_FIXTURE/detached/pid"; sleep 30'\'' & while [[ ! -f $CI_CONTROL_FIXTURE/detached/pid ]]; do sleep 0.02; done') || code=$?
    [[ $code == 124 || $code == 137 ]] || die "detached host writer escaped the deadline: exit $code"
