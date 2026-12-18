[private]
_test-android:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    export ACACIA_CI_STATE=$temporary/state
    CI_STATE=$ACACIA_CI_STATE
    check() { "$@" >/dev/null || die "assertion failed: $*"; }
    reject() { if ( "$@" ) >"$temporary/rejected.log" 2>&1; then die "unexpected success: $*"; fi; }
    mkdir -p "$CI_STATE" "$temporary/root" "$temporary/bin"
    jq -n --arg state "$CI_STATE" '{state:$state,owner:"android-test",cluster:"test",namespace:"acacia-ci",kvm:true,
        workers:3,worker_cpus:4,worker_memory_mib:4096,worker_disk_mib:16384,
        cache_endpoint:"redis://cache:6666",container_cache_endpoint:"redis://container-cache:6666"}' >"$CI_STATE/config.json"
    jq -n '{reference:("worker@sha256:"+("a"*64)),android:{reference:("android@sha256:"+("b"*64))}}' >"$CI_STATE/worker-image.json"
    root=$temporary/root
    cat >"$root/justfile" <<'JUST'
    set positional-arguments
    plan *args:
        @printf '{"steps":[1]}\n'
    check *args:
        @test "$ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID" = emulator-5554
        @printf '%s\n' "$@" > selection
    JUST
    git init --quiet --template= "$root"
    git -C "$root" add justfile
    git -C "$root" -c user.name=fixture -c user.email=fixture@example.invalid commit --quiet -m fixture
    spec=$(ci _capture --root "$root" --tier android)
    check jq -e '.cpus == 6 and .memory_mib == 10240 and .image == ("worker@sha256:"+("a"*64)) and
        .android == {image:("android@sha256:"+("b"*64)),cpus:2,memory_mib:6144}' <<<"$spec"
    name=$(jq -r .id <<<"$spec")
    config; run_dir "$name"
    baseline=$(worker_spec kubernetes)
    check jq -e '.cpus == 4 and .memory_mib == 4096 and .env.CARGO_BUILD_JOBS == "4" and
        .env.RUST_TEST_THREADS == "4" and .env.NEXTEST_TEST_THREADS == "4" and
        .env.ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID == "emulator-5554" and .env.ADB_SERVER_SOCKET == "tcp:127.0.0.1:5037" and
        .env.SCCACHE_REDIS_ENDPOINT == "redis://cache:6666"' <<<"$baseline"
    manifest=$(ci _job "$name")
    check jq -e --argjson spec "$spec" '.spec.template.spec as $pod |
        ($pod.initContainers | length) == 2 and ($pod.containers | length) == 1 and
        ($pod.initContainers[1] | .name == "android" and .image == $spec.android.image and .restartPolicy == "Always" and
          .resources.requests == .resources.limits and .resources.limits == {cpu:"2",memory:"6144Mi","acacia.ci/kvm":"1"} and
          .env == [{name:"ACACIA_ANDROID_CPUS",value:"2"}] and .securityContext.privileged != true) and
        ($pod.containers[0] | .resources.limits.cpu == "4" and .resources.limits.memory == "4096Mi" and
          (.resources.limits | has("acacia.ci/kvm") | not)) and
        ($pod.initContainers[0].resources.limits | has("acacia.ci/kvm") | not) and
        all($pod.volumes[]; (.hostPath.path // "" | startswith("/dev/") | not))' <<<"$manifest"
    check test "$(ci _available "$name" 6 10240)" = true
    touch "$CI_RUN/submitted.json"
    check test "$(ci _available another-android 6 10240)" = false
    rm "$CI_RUN/submitted.json"
    reject ci _repeat "$name" container android-fixture 1
    # Both backends retain the ordinary worker baseline without an Android allocation.
    CI_SPEC=$(jq 'del(.android) | .tiers=["linux"] | .cpus=4 | .memory_mib=4096' <<<"$spec")
    for backend in kubernetes container; do
        check jq -e '.cpus == 4 and .memory_mib == 4096 and .env.CARGO_BUILD_JOBS == "4" and
            (.env | has("ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID") | not)' <<<"$(worker_spec "$backend")"
    done
    CI_SPEC=$(jq '.tiers=["ui"]' <<<"$CI_SPEC")
    check jq -e '.cpus == 4 and .memory_mib == 4096 and .caches == {} and
        (.env | has("RUSTC_WRAPPER") | not)' <<<"$(worker_spec kubernetes)"
    resized=$(ci _capture --root "$root" --tier android --cpus 2 --memory-mib 3072)
    CI_SPEC=$resized
    check jq -e '.cpus == 2 and .memory_mib == 3072 and .env.CARGO_BUILD_JOBS == "2"' <<<"$(worker_spec kubernetes)"
    reject ci _capture --root "$root" --tier android --backend container
    reject ci _capture --root "$root" --tier android --tier linux
    reject ci _capture --root "$root" --tier android --command true
    reject ci _capture --root "$root" --tier android --cpus 13
    reject ci _capture --root "$root" --tier android --memory-mib 8192
    cp "$CI_STATE/worker-image.json" "$temporary/images.json"
    jq 'del(.android)' "$temporary/images.json" >"$CI_STATE/worker-image.json"
    reject ci _capture --root "$root" --tier android
    cp "$temporary/images.json" "$CI_STATE/worker-image.json"
    atomic "$CI_STATE/config.json" jq '.kvm=false' "$CI_STATE/config.json"
    reject ci _capture --root "$root" --tier android
    check jq -e '.nodes[0].extraMounts | all(.containerPath != "/dev/kvm")' <<<"$(ci _kind-config)"
    atomic "$CI_STATE/config.json" jq '.kvm=true' "$CI_STATE/config.json"
    cat >"$temporary/bin/adb" <<'SH'
    #!/usr/bin/env bash
    set -euo pipefail
    [[ $ADB_SERVER_SOCKET == tcp:127.0.0.1:5037 && $* == '-s emulator-5554 shell getprop sys.boot_completed' ]]
    if [[ -n ${CI_ANDROID_NOT_READY:-} ]]; then exit 1; fi
    printf '1\r\n'
    SH
    cat >"$temporary/bin/sccache" <<'SH'
    #!/usr/bin/env bash
    printf '{}\n'
    SH
    chmod +x "$temporary/bin/adb" "$temporary/bin/sccache"
    export PATH="$temporary/bin:$PATH" ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID=emulator-5554 ADB_SERVER_SOCKET=tcp:127.0.0.1:5037
    export ACACIA_INPUT=$CI_STATE/runs/$name/input ACACIA_RESULTS=$CI_STATE/runs/$name/results ACACIA_WORKSPACE=$temporary/workspace
    ACACIA_CONTRACT=$(jq -r .input_sha256 "$ACACIA_INPUT/../contract.json")
    export ACACIA_CONTRACT
    ci _worker
    result=("$ACACIA_RESULTS"/*/result.json)
    check jq -e '.outcome == "passed" and .metrics[0].command[-1] == "_android-wait" and
        .metrics[1].command == ["just","plan","android","--engine-profile","full","--json"] and
        .metrics[2].command[0:5] == ["just","check","android","--engine-profile","full"] and
        .metrics[2].command[-1] == "--keep-going"' "${result[0]}"
    check jq -e -L "$CI_RECIPES" --argjson spec "$(cat "$ACACIA_INPUT/spec.json")" --arg contract "$ACACIA_CONTRACT" \
        'include "evidence"; valid_attempt($spec;$contract;.attempt)' "${result[0]}"
    check grep -Fx -- --keep-going "$ACACIA_WORKSPACE/source/selection"
    # The enclosing worker deadline bounds a device that never becomes ready.
    pending=$(ci _capture --root "$root" --tier android --deadline 1)
    name=$(jq -r .id <<<"$pending")
    export ACACIA_INPUT=$CI_STATE/runs/$name/input ACACIA_RESULTS=$CI_STATE/runs/$name/results ACACIA_WORKSPACE=$temporary/pending
    ACACIA_CONTRACT=$(jq -r .input_sha256 "$ACACIA_INPUT/../contract.json")
    export ACACIA_CONTRACT CI_ANDROID_NOT_READY=1
    reject ci _worker
    result=("$ACACIA_RESULTS"/*/result.json)
    check jq -e '.outcome == "timed-out" and all(.metrics[]; .command[0] != "just")' "${result[0]}"
