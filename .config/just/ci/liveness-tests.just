[private]
_test-worker-liveness root directory:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    root=$1; directory=$2
    mkdir -p "$directory/bin"
    cleanup() {
        for path in "$directory"/*/source/held.pid "$directory"/*/finalizer.pid; do
            read -r pid <"$path"
            kill -KILL "$pid" 2>/dev/null || true
        done
    }
    trap cleanup EXIT
    cat >"$directory/bin/sccache" <<'SH'
    #!/usr/bin/env bash
    if [[ ${CI_TEST_FINALIZER:-false} == true && $1 == --stop-server ]]; then
        printf '%s\n' "$$" >"$ACACIA_WORKSPACE/finalizer.pid"
        trap '' TERM
        while :; do sleep 1; done
    fi
    printf '{}\n'
    SH
    chmod +x "$directory/bin/sccache"
    export CI_TEST_TIMEOUT
    CI_TEST_TIMEOUT=$(command -v timeout)
    cat >"$directory/bin/timeout" <<'SH'
    #!/usr/bin/env bash
    set -eu
    # Only the outer worker deadline may release this held finalizer.
    if [[ ${CI_TEST_FINALIZER:-false} == true && " $* " == *" sccache --stop-server " ]]; then
        exec sccache --stop-server
    fi
    exec "$CI_TEST_TIMEOUT" "$@"
    SH
    chmod +x "$directory/bin/timeout"
    export PATH="$directory/bin:$PATH"
    export ACACIA_BENCH_HOME=$directory/bench-state
    check() { "$@" >/dev/null || die "worker liveness assertion failed: $*"; }
    # Allow source setup and normal forced cleanup to complete. Only the
    # condition-held finalizer needs to exhaust the outer worker deadline.
    deadline=8
    for case in stdout stderr detached late failed finalizer; do
        command='trap "" TERM; printf "%s\n" "$$" > held.pid; while :; do sleep 1; done'
        case $case in
            stdout|failed) command="bash -c '$command' &" ;;
            stderr) command="bash -c '$command' >/dev/null &" ;;
            detached) command="setsid bash -c '$command' &" ;;
            late)
                late_wait='while kill -0 "$PPID" 2>/dev/null; do sleep 0.02; done; printf "late output\\n"; while :'
                command=${command/while :/$late_wait}
                command="bash -c '$command' &"
                ;;
            finalizer) command=true ;;
        esac
        if [[ $case != finalizer ]]; then command+=' while [[ ! -f held.pid ]]; do sleep 0.02; done'; fi
        if [[ $case == failed ]]; then command+='; exit 7'; else command+='; exit 0'; fi
        spec=$(ci _capture --root "$root" --deadline "$deadline" --command bash -c "$command")
        name=$(jq -r .id <<<"$spec")
        export ACACIA_INPUT=$CI_STATE/runs/$name/input ACACIA_RESULTS=$CI_STATE/runs/$name/results ACACIA_WORKSPACE=$directory/$case CI_TEST_FINALIZER=false
        [[ $case != finalizer ]] || export CI_TEST_FINALIZER=true
        if ACACIA_CONTRACT=$(jq -r .input_sha256 "$ACACIA_INPUT/../contract.json") ci _worker >"$directory/$case.log" 2>&1; then die "worker passed after $case cleanup stalled"; fi
        results=("$ACACIA_RESULTS"/*/result.json)
        check test "${#results[@]}" -eq 1
        attempt=$(jq -r .attempt "${results[0]}")
        lease=$ACACIA_BENCH_HOME/jobs/$attempt.lock
        check test ! -e "$lease"
        if [[ $case == failed ]]; then
            check jq -e '.outcome == "failed" and .metrics[0].exit_code == 7 and .metrics[0].command_outcome == "failed"' "${results[0]}"
        else
            check jq -e '(.outcome == "timed-out" or .outcome == "infrastructure-failed") and .metrics[0].exit_code == 0 and (.supervision.timed_out or .metrics[0].cleanup_forced)' "${results[0]}"
        fi
        if [[ $case != detached && -f $ACACIA_WORKSPACE/source/held.pid ]]; then
            state=$(ps -o stat= -p "$(cat "$ACACIA_WORKSPACE/source/held.pid")") || true
            [[ -z $state || $state == Z* ]] || die 'command descendant survived cleanup'
        fi
        if [[ $case == finalizer ]]; then
            check test -f "$ACACIA_WORKSPACE/finalizer.pid"
            check jq -e '.supervision.timed_out' "${results[0]}"
        fi
        if [[ -f $ACACIA_WORKSPACE/finalizer.pid ]]; then
            state=$(ps -o stat= -p "$(cat "$ACACIA_WORKSPACE/finalizer.pid")") || true
            [[ -z $state || $state == Z* ]] || die 'timed-out finalizer survived cleanup'
        fi
        cleanup
    done
    mkdir -p "$directory/plan-source"
    cat >"$directory/plan-source/justfile" <<'JUST'
    plan *args:
        #!/usr/bin/env bash
        bash -c 'trap "" TERM; echo $$ > held.pid; while :; do sleep 1; done' >/dev/null &
        while [[ ! -f held.pid ]]; do sleep 0.02; done
        printf '{"steps":[1]}\n'
    check *args:
        @true
    JUST
    git init --quiet --template= "$directory/plan-source"
    git -C "$directory/plan-source" add justfile
    git -C "$directory/plan-source" -c user.name=test -c user.email=test@example.invalid commit --quiet -m fixture
    spec=$(ci _capture --root "$directory/plan-source" --deadline "$deadline")
    name=$(jq -r .id <<<"$spec")
    export ACACIA_INPUT=$CI_STATE/runs/$name/input ACACIA_RESULTS=$CI_STATE/runs/$name/results ACACIA_WORKSPACE=$directory/plan CI_TEST_FINALIZER=false
    if ACACIA_CONTRACT=$(jq -r .input_sha256 "$ACACIA_INPUT/../contract.json") ci _worker >"$directory/plan.log" 2>&1; then die 'separate stderr reader escaped supervision'; fi
    results=("$ACACIA_RESULTS"/*/result.json)
    check jq -e '.outcome != "passed" and .metrics[0].exit_code == 0 and (.supervision.timed_out or .metrics[0].cleanup_forced)' "${results[0]}"
