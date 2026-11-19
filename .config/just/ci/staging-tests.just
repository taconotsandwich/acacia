[private]
_test-staging:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    export ACACIA_CI_STATE=$temporary/state
    CI_STATE=$ACACIA_CI_STATE
    mkdir -p "$CI_STATE" "$temporary/source"
    git init --quiet --template= "$temporary/source"
    git -C "$temporary/source" -c user.name=test -c user.email=test@example.invalid commit --quiet --allow-empty -m fixture
    jq -n '{owner:"fixture",workers:1,worker_cpus:1,worker_memory_mib:8192,worker_disk_mib:1024}' >"$CI_STATE/config.json"
    jq -n '{reference:("worker@sha256:"+("a"*64))}' >"$CI_STATE/worker-image.json"
    jq -n '{complete:true,platform:"linux/amd64",revision:("a"*40),images:[{variant:"rust",passed:true,reference:("server@sha256:"+("a"*64)),image_id:("sha256:"+("b"*64))}]}' >"$temporary/published.json"
    reserve() { ci _stage-reserve "$temporary/published.json" rust "$temporary/source"; }
    check() { "$@" >/dev/null || die "staging assertion failed: $*"; }
    if reserve >"$temporary/rejected" 2>&1; then die 'one CPU staging admission succeeded'; fi
    check test ! -d "$CI_STATE/stages"
    jq '.workers=4 | .worker_memory_mib=2048' "$CI_STATE/config.json" | atomic "$CI_STATE/config.json"
    for i in {1..4}; do
        (if reserve >"$temporary/name-$i" 2>"$temporary/error-$i"; then touch "$temporary/accepted-$i"; fi) &
    done
    wait
    accepted=("$temporary"/accepted-*)
    check test "${#accepted[@]}" -eq 2
    stages=("$CI_STATE"/stages/*/stage.json)
    check test "${#stages[@]}" -eq 2
    check test "$(ci _available unrelated 1 1024)" = false
    for path in "${stages[@]}"; do
        test_run=$(jq -r .test_run "$path")
        check test "$(ci _available "$test_run" 1 1024)" = true
        mkdir -p "$CI_STATE/runs/$test_run/input"
        jq -n --arg id "$test_run" '{id:$id,backend:"kubernetes",cpus:1,memory_mib:1024}' >"$CI_STATE/runs/$test_run/input/spec.json"
        printf '{}\n' >"$CI_STATE/runs/$test_run/submitted.json"
    done
    for path in "${stages[@]}"; do check test "$(ci _available "$(jq -r .test_run "$path")" 1 1024)" = true; done
    # Stage reservations count toward the worker limit even with ample CPUs.
    jq '.workers=2 | .worker_cpus=8 | .worker_memory_mib=4096' "$CI_STATE/config.json" | atomic "$CI_STATE/config.json"
    if reserve >"$temporary/rejected" 2>&1; then die 'staging exceeded max_runs'; fi
    rm -rf "$CI_STATE/runs"
    for path in "${stages[@]}"; do jq '.phase="cleaned"' "$path" | atomic "$path"; done
    check test "$(ci _available unrelated 1 1024)" = true
    reserve >/dev/null
