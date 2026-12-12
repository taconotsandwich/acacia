# Check source isolation, artifact contracts and worker outcomes without a cluster.
[group("validation")]
test:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    temporary=$(mktemp -d)
    export JUST_TEMPDIR=$temporary
    trap 'rm -rf -- "$temporary"' EXIT
    export ACACIA_CI_STATE=$temporary/state
    CI_STATE=$ACACIA_CI_STATE
    export ACACIA_EXTRA_DISK_PATHS=$temporary
    # Nested fixture workers must not reuse the enclosing worker's identity,
    # benchmark lease or step-log output directory.
    unset ACACIA_ATTEMPT ACACIA_BENCH_JOB_LEASE ACACIA_OUTPUT
    export ACACIA_BENCH_HOME=$temporary/bench-state
    passed=0
    worker() { ACACIA_CONTRACT=$(jq -r .input_sha256 "$ACACIA_INPUT/../contract.json") ci _worker; }
    check() { "$@" >/dev/null || die "assertion failed: $*"; }
    reject() { if ( "$@" ) >"$temporary/rejected.log" 2>&1; then die "unexpected success: $*"; fi; }
    record() { passed=$((passed+1)); printf 'ok %s - %s\n' "$passed" "$1"; }
    just --justfile "$CI_RECIPES/mod.just" --dump --dump-format json >"$temporary/recipes.json"
    while IFS= read -r recipe; do
        jq -r --arg name "$recipe" '.recipes[$name].body | map(join("")) | join("\n")' "$temporary/recipes.json" | bash -n
    done < <(jq -r '.recipes | to_entries[] | select(.value.shebang) | .key' "$temporary/recipes.json")
    for script in "$CI_RECIPES/common.sh" "$CI_RECIPES/../../../containers/fedora/worker" "$CI_RECIPES/../../../containers/fedora/session" "$CI_RECIPES/../../../containers/kde/session" "$CI_RECIPES/../../../containers/kde/check" "$CI_RECIPES/../../../containers/android/device" "$CI_RECIPES/../../../containers/android/run" "$CI_RECIPES/worker-runtime"; do
        bash -n "$script"
    done
    record 'every shell recipe parses as Bash'
    ci _test-catalog
    record 'the any, any-dev-only-host, host, dev-only-host, web, no-std and net tiers each hold exactly the steps of their label, any and any-dev-only-host steps are required, fast steps run on both dev hosts, target, macos and linux steps keep to their own tier, qemu steps are in linux, each platform tier keeps its gate, and one tierless groups recipe hands the runner its build groups'
    ci _test-state
    record 'state publication and complete inventories propagate producer failures'
    ci _test-evidence
    record 'settled verdicts bind complete attempt identities and reject invalid evidence'
    root=$temporary/repo
    mkdir -p "$root" "$CI_STATE"
    git init --quiet --template= "$root"
    git -C "$root" config user.name 'CI test'
    git -C "$root" config user.email ci@example.invalid
    printf 'committed\n' >"$root/tracked"
    printf 'target/\n.env\n' >"$root/.gitignore"
    git -C "$root" add .
    git -C "$root" commit --quiet -m fixture
    printf 'edited\n' >"$root/tracked"
    printf 'added\n' >"$root/new file"
    git -C "$root" add --intent-to-add 'new file'
    printf 'untracked\n' >"$root/loose"
    printf 'ignored\n' >"$root/.env"
    commit=$(ci _snapshot "$root" "$temporary/commit.tar")
    worktree=$(ci _snapshot "$root" "$temporary/worktree.tar" worktree)
    mkdir "$temporary/commit" "$temporary/worktree"
    tar -xf "$temporary/commit.tar" -C "$temporary/commit"
    tar -xf "$temporary/worktree.tar" -C "$temporary/worktree"
    printf 'changed again\n' >"$root/tracked"
    check test "$(cat "$temporary/commit/source/tracked")" = committed
    check test "$(cat "$temporary/worktree/source/tracked")" = edited
    check test -f "$temporary/worktree/source/new file"
    check test ! -e "$temporary/worktree/source/loose"
    check test ! -e "$temporary/worktree/source/.env"
    check test "$(git -C "$temporary/worktree/source" rev-parse HEAD)" = "$(jq -r .revision <<<"$worktree")"
    record 'commit and worktree snapshots own independent Git state'
    rm "$root/tracked"
    ci _snapshot "$root" "$temporary/deleted.tar" worktree >/dev/null
    reject tar -tf "$temporary/deleted.tar" source/tracked
    record 'worktree deletion stays deleted'
    ln -s /etc/passwd "$root/outside"
    git -C "$root" add --intent-to-add outside
    reject ci _snapshot "$root" "$temporary/escape.tar" worktree
    git -C "$root" reset --quiet -- outside
    rm "$root/outside"
    record 'source links cannot escape the workspace'
    mkdir "$root/nested"
    git init --quiet --template= "$root/nested"
    printf nested >"$root/nested/file"
    git -C "$root/nested" add .
    git -C "$root/nested" -c user.name=test -c user.email=ci@example.invalid commit --quiet -m fixture
    ci _snapshot "$root" "$temporary/nested.tar" worktree >/dev/null
    reject tar -tf "$temporary/nested.tar" source/nested
    rm -rf "$root/nested"
    record 'a nested repository the index does not name stays out of the snapshot'
    ci _test-android
    record 'Android freezes both images, preserves the saved worker size and charges its device, allocates KVM only to its sidecar and waits for boot before checking with keep-going'
    ci _test-source-layouts
    record 'both source modes reject staged, initialized and uninitialized gitlinks'
    ci _test-worker-images
    record 'image publication pins all three digests atomically and pruning retains current and queued images'
    mkdir "$temporary/artifacts"
    printf '<testsuite/>\n' >"$temporary/artifacts/report.xml"
    artifact=$(ci _artifacts "$temporary/artifacts" "$temporary/results.tar" 16384 '["report.xml","missing"]')
    check jq -e '.missing == ["missing"] and (.sha256|length) == 64' <<<"$artifact"
    check test "$(tar -xOf "$temporary/results.tar" report.xml)" = '<testsuite/>'
    record 'artifact receipt records content and missing outputs'
    ln -s /etc/passwd "$temporary/artifacts/escape"
    reject ci _artifacts "$temporary/artifacts" "$temporary/escape.tar" 1000 '["escape"]'
    reject ci _artifacts "$temporary/artifacts" "$temporary/large.tar" 1 '["report.xml"]'
    reject ci _artifacts "$temporary/artifacts" "$temporary/git.tar" 1000 '["../repo/.git/config"]'
    reject inventory "$temporary/artifacts"
    record 'artifact links, traversal and budget overflow are rejected'
    hash=$(printf '%064d' 0)
    jq -n --arg hash "$hash" '{complete:true,platform:"linux/amd64",revision:("a"*40),images:[{variant:"rust",passed:true,reference:("localhost/test@sha256:"+$hash),image_id:("sha256:"+$hash)}]}' >"$temporary/published.json"
    ci _approved "$temporary/published.json" rust >/dev/null
    reject ci _approved "$temporary/published.json" missing
    jq '.images[0].reference="localhost/test:mutable"' "$temporary/published.json" >"$temporary/mutable.json"
    reject ci _approved "$temporary/mutable.json" rust
    record 'staging selects exactly one tested immutable image'
    jq -n --arg state "$CI_STATE" '{state:$state,owner:"test",cluster:"test",namespace:"acacia-ci",registry_port:5055,node_image:("kindest/node@sha256:"+("a"*64)),kvm:true,gpu_shares:8,gpu_udmabuf:true,gpu_render_nodes:["/dev/dri/renderD128","/dev/dri/renderD129"],workers:2,worker_cpus:8,worker_memory_mib:4096,worker_disk_mib:12288,cache_endpoint:"redis://cache:6666",kubeconfig:($state+"/kubeconfig")}' >"$CI_STATE/config.json"
    jq -n --arg reference "localhost/worker@sha256:$hash" '{reference:$reference,kde:{reference:("localhost/kde@sha256:"+("1"*64))}}' >"$CI_STATE/worker-image.json"
    for tier in any any-dev-only-host host dev-only-host linux web no-std; do
        selected=$(ci _capture --root "$root" --tier "$tier")
        expected=$(jq -r .reference "$CI_STATE/worker-image.json")
        check jq -e --arg image "$expected" '.image == $image' <<<"$selected"
        check jq -e --arg image "$expected" '.spec.template.spec | .containers[0].image == $image and .initContainers[0].image == $image' <<<"$(ci _job "$(jq -r .id <<<"$selected")")"
    done
    selected=$(ci _capture --root "$root")
    check jq -e --arg image "$(jq -r .reference "$CI_STATE/worker-image.json")" '.image == $image' <<<"$selected"
    selected=$(ci _capture --root "$root" --tier linux --image "localhost/override@sha256:$hash")
    check jq -e --arg image "localhost/override@sha256:$hash" '.image == $image' <<<"$selected"
    cp "$CI_STATE/worker-image.json" "$temporary/images.json"
    atomic "$CI_STATE/worker-image.json" jq 'del(.kde)' "$temporary/images.json"
    reject ci _capture --root "$root" --tier ui
    cp "$temporary/images.json" "$CI_STATE/worker-image.json"
    record 'default tiers retain the base image, explicit images win and UI requires its own artifacts and runtime image'
    spec=$(ci _capture --root "$root" --cpus 2 --memory-mib 512 --command bash -ec 'test "$ACACIA_CHECK_UNIT" = 1; printf "stdout evidence\n"; printf "stderr evidence\n" >&2; exit 7')
    check jq -e --arg image "$(jq -r .reference "$CI_STATE/worker-image.json")" '.image == $image' <<<"$spec"
    name=$(jq -r .id <<<"$spec")
    manifest=$(ci _job "$name")
    check jq -e '.spec.backoffLimit == 0 and (.spec.template.spec as $pod |
        $pod.automountServiceAccountToken == false and $pod.shareProcessNamespace == true and
        ($pod.containers[0] | .resources.limits.cpu == "2" and .resources.requests.memory == "512Mi" and
          .resources.requests["acacia.ci/gpu"] == "1" and .resources.limits["acacia.ci/gpu"] == "1") and
        ([$pod.containers[], $pod.initContainers[]] | all(
          .securityContext.readOnlyRootFilesystem == true and .securityContext.allowPrivilegeEscalation == false and
          .securityContext.privileged != true and (.securityContext.capabilities.add // [] | length) == 0)) and
        ($pod.initContainers[0].resources.requests | has("acacia.ci/gpu") | not) and
        all($pod.volumes[]; (.hostPath.path // "" | startswith("/dev/") | not)))' <<<"$manifest"
    check jq -e '.nodes[0].extraMounts | any(.hostPath == "/dev/dri" and .containerPath == "/dev/dri")' <<<"$(ci _kind-config)"
    check jq -e '.nodes[0].extraMounts | any(.hostPath == "/dev/kvm" and .containerPath == "/dev/kvm")' <<<"$(ci _kind-config)"
    check jq -e '.spec.template.spec as $pod |
        ($pod.containers[0].args[-1] | fromjson | .name == "kvm" and .groups == [{count:2,paths:[{path:"/dev/kvm",permissions:"rw"}]}]) and
        ($pod.volumes | any(.hostPath == {path:"/dev/kvm",type:"CharDevice"})) and
        $pod.containers[0].securityContext.privileged != true' <<<"$(ci _kvm-plugin)"
    plugin=$(ci _gpu-plugin)
    check jq -e '.spec.template.spec.containers[0] |
        (.image | test("@sha256:[a-f0-9]{64}$")) and
        .securityContext.readOnlyRootFilesystem == true and .securityContext.allowPrivilegeEscalation == false and
        .securityContext.privileged != true and (.securityContext.capabilities.add // [] | length) == 0 and
        (.args[-1] | fromjson | .groups == [{count:8,paths:[{path:"/dev/dri/renderD128",permissions:"rw"},{path:"/dev/dri/renderD129",permissions:"rw"},{path:"/dev/udmabuf",permissions:"rw"}]}])' <<<"$plugin"
    check jq -e '.nodes[0].extraMounts | any(.hostPath == "/dev/udmabuf" and .containerPath == "/dev/udmabuf")' <<<"$(ci _kind-config)"
    atomic "$CI_STATE/config.json" jq '.gpu_render_nodes=[]' "$CI_STATE/config.json"
    check jq -e '.spec.template.spec.containers[0].resources.limits["acacia.ci/gpu"] == "1"' <<<"$(ci _job "$name")"
    check jq -e '.spec.template.spec as $pod | ($pod.containers[0].args[-1] | fromjson | .groups[0].paths == [{path:"/dev/udmabuf",permissions:"rw"}]) and all($pod.volumes[]; .name != "dri")' <<<"$(ci _gpu-plugin)"
    atomic "$CI_STATE/config.json" jq '.gpu_render_nodes=[] | .gpu_udmabuf=false' "$CI_STATE/config.json"
    check jq -e '.spec.template.spec.containers[0].resources | [.requests,.limits] | all(has("acacia.ci/gpu") | not)' <<<"$(ci _job "$name")"
    check jq -e '.nodes[0].extraMounts | all(.containerPath != "/dev/dri")' <<<"$(ci _kind-config)"
    reject ci _capture --root "$root" --cpus 17
    reject ci _capture --root "$root" --jobs 1
    record 'submission enforces budgets, has no step jobs, and produces bounded Jobs'
    check jq -e '.spec.template.spec as $pod | [$pod.volumes[] | .hostPath.path // empty | select(startswith("/acacia-ci/caches/"))] == ["/acacia-ci/caches/cargo-registry","/acacia-ci/caches/cargo-git","/acacia-ci/caches/nuget"]
        and ([$pod.containers[0].volumeMounts[] | select(.name | IN("cargo-registry","cargo-git","nuget")) | .mountPath] == ["/root/.cargo/registry","/root/.cargo/git","/root/.nuget/packages"])
        and ($pod.containers[0].env | any(.name == "SCCACHE_REDIS_EXPIRATION" and .value == "86400"))' <<<"$manifest"
    record 'workers share what builds download, and what they compile expires from the cache after a day'
    check jq -e '.spec.template.spec as $pod |
        ($pod.volumes | any(.name == "bench" and .hostPath == {path:"/acacia-ci/bench",type:"Directory"})) and
        ($pod.containers[0].volumeMounts | any(.name == "bench" and .mountPath == "/root/.local/state/acacia/bench")) and
        ($pod.containers[0].env | any(.name == "ACACIA_BENCH_HOME" and .value == "/root/.local/state/acacia/bench"))' <<<"$manifest"
    printf 'baseline reason retained\n' >"$CI_STATE/bench/persistence"
    ci _job "$name" >/dev/null
    check grep -Fx 'baseline reason retained' "$CI_STATE/bench/persistence"
    record 'benchmark state persists under the machine CI state outside disposable worker homes'
    mkdir "$temporary/bin"
    printf '#!/usr/bin/env bash\nprintf "{}\\n"\n' >"$temporary/bin/sccache"
    chmod +x "$temporary/bin/sccache"
    export PATH="$temporary/bin:$PATH" GIT_CONFIG_GLOBAL="$temporary/gitconfig"
    export ACACIA_INPUT=$CI_STATE/runs/$name/input ACACIA_RESULTS=$CI_STATE/runs/$name/results ACACIA_WORKSPACE=$temporary/workspace
    reject worker
    result=("$ACACIA_RESULTS"/*/result.json)
    check jq -e '.outcome == "failed" and .metrics[0].exit_code == 7' "${result[0]}"
    log=("$ACACIA_RESULTS"/*/workload-0.log)
    check grep -q 'stdout evidence' "${log[0]}"
    check grep -q 'stderr evidence' "${log[0]}"
    record 'worker preserves both output streams and original failure code'
    spec=$(ci _capture --root "$root" --deadline 1 --command sleep 30)
    name=$(jq -r .id <<<"$spec")
    export ACACIA_INPUT=$CI_STATE/runs/$name/input ACACIA_RESULTS=$CI_STATE/runs/$name/results ACACIA_WORKSPACE=$temporary/timeout-workspace
    start=$SECONDS
    reject worker
    result=("$ACACIA_RESULTS"/*/result.json)
    check jq -e '.outcome == "timed-out"' "${result[0]}"
    check test "$((SECONDS-start))" -lt 10
    record 'worker deadline stops a real child process'
    spec=$(ci _capture --root "$root" --command bash -c 'exit 124')
    name=$(jq -r .id <<<"$spec")
    export ACACIA_INPUT=$CI_STATE/runs/$name/input ACACIA_RESULTS=$CI_STATE/runs/$name/results ACACIA_WORKSPACE=$temporary/exit124-workspace
    reject worker
    result=("$ACACIA_RESULTS"/*/result.json)
    check jq -e '.outcome == "failed" and .metrics[0].exit_code == 124' "${result[0]}"
    record 'ordinary exit 124 is not confused with the worker deadline'
    check jq -e '.tiers == ["any","any-dev-only-host","host","dev-only-host","linux","web","no-std"] and .skip_tiers == []' <<<"$spec"
    record 'a capture without a tier selects every tier a Linux worker runs'
    check jq -e '.cpus == 8 and .memory_mib == 4096 and .disk_mib == 12288' <<<"$spec"
    record 'a submission without a size takes the saved worker size'
    shared=$(ci _capture --root "$root" --tier host --skip-tier any --snapshot-of "$name" --command true)
    check jq -e --argjson first "$spec" '.tiers == ["host"] and .skip_tiers == ["any"] and .source == $first.source' <<<"$shared"
    check test "$CI_STATE/runs/$name/input/source.tar" -ef "$CI_STATE/runs/$(jq -r .id <<<"$shared")/input/source.tar"
    record 'a later tier skips the earlier ones and shares their snapshot'
    check jq -e '.workers == 4 and .worker_cpus == 8 and .worker_memory_mib == 8192 and .worker_disk_mib == 16384 and .gpu_shares == 8' <<<"$(ACACIA_CI_STATE=$temporary/unset ci _settings)"
    record 'the CI starts with 4 workers of 8 CPUs, 8 GiB and 16 GiB of disk'
    check jq -e '.workers == 4 and .worker_cpus == 6 and .worker_memory_mib == 3072 and .worker_disk_mib == 20480 and .gpu_shares == 12 and .owner == "test"' \
        <<<"$(ci _settings --workers 4 --cpus 6 --memory-mib 3072 --disk-mib 20480 --gpu-shares 12)"
    reject ci _settings --cluster other
    reject ci _settings --registry-port 5056
    reject ci _settings --gpu-shares 0
    reject ci _settings --gpu-shares -1
    reject ci _settings --workers 0
    reject ci _settings --max-runs 2
    record 'the worker count and size change after setup, the cluster does not'
    cat >"$root/justfile" <<'JUST'
    set positional-arguments
    plan *args:
        @printf '{"steps":[1]}\n'
        @printf 'plan diagnostic\n' >&2
    check *args:
        @printf 'report\n' > report.txt
    JUST
    git -C "$root" add --intent-to-add justfile
    spec=$(ci _capture --root "$root" --source worktree --artifact report.txt)
    name=$(jq -r .id <<<"$spec")
    export ACACIA_INPUT=$CI_STATE/runs/$name/input ACACIA_RESULTS=$CI_STATE/runs/$name/results ACACIA_WORKSPACE=$temporary/plan-workspace
    worker
    result=("$ACACIA_RESULTS"/*/result.json)
    check jq -e '
        .outcome == "passed" and .artifacts.missing == [] and
        (.phases | .unpack_seconds >= 0 and .plan_seconds >= 0 and .workload_seconds >= 0 and .artifacts_seconds >= 0) and
        (.io_accounting == null or (.io_accounting | has("rbytes") and has("wbytes") and has("rios") and has("wios"))) and
        (.pressure_accounting == null or (.pressure_accounting | has("cpu") and has("memory") and has("io")))
    ' "${result[0]}"
    if [[ -r /sys/fs/cgroup/io.stat ]]; then check jq -e '.io_accounting != null' "${result[0]}"; fi
    if [[ -r /sys/fs/cgroup/cpu.pressure || -r /sys/fs/cgroup/memory.pressure || -r /sys/fs/cgroup/io.pressure ]]; then
        check jq -e '.pressure_accounting != null' "${result[0]}"
    fi
    plans=("$ACACIA_RESULTS"/*/plan.json)
    check jq -e '.steps == [1]' "${plans[0]}"
    errors=("$ACACIA_RESULTS"/*/plan.log)
    check grep -q 'plan diagnostic' "${errors[0]}"
    record 'verifier plan JSON stays separate from diagnostics'
    spec=$(ci _capture --root "$root" --artifact absent --command true)
    name=$(jq -r .id <<<"$spec")
    export ACACIA_INPUT=$CI_STATE/runs/$name/input ACACIA_RESULTS=$CI_STATE/runs/$name/results ACACIA_WORKSPACE=$temporary/missing-workspace
    reject worker
    result=("$ACACIA_RESULTS"/*/result.json)
    check jq -e '.outcome == "infrastructure-failed" and .artifacts.missing == ["absent"]' "${result[0]}"
    record 'missing required artifacts fail an otherwise passing worker'
    spec=$(ci _capture --root "$root" --output-mib 1 --command bash -c 'head -c 33554432 /dev/zero; sleep 3')
    name=$(jq -r .id <<<"$spec")
    export ACACIA_INPUT=$CI_STATE/runs/$name/input ACACIA_RESULTS=$CI_STATE/runs/$name/results ACACIA_WORKSPACE=$temporary/noisy-workspace
    reject worker
    result=("$ACACIA_RESULTS"/*/result.json)
    check jq -e '.outcome == "infrastructure-failed" and (.error | contains("output"))' "${result[0]}"
    log=("$ACACIA_RESULTS"/*/workload-0.log)
    check test "$(stat -c %s "${log[0]}")" -lt 1048576
    overflow=("$ACACIA_RESULTS"/*/output-overflow.json)
    check jq -e '.truncated == true' "${overflow[0]}"
    check test "$(du -sb "$ACACIA_RESULTS" | cut -f1)" -lt 1048576
    record 'fast output is bounded while writing and cannot pass after truncation'
    reject ci _artifacts "$temporary/artifacts" "$temporary/headers.tar" 1000 '["report.xml"]'
    check test ! -e "$temporary/headers.tar"
    record 'archive headers and padding must fit the storage reservation'
    (
        source "$CI_RECIPES/output.sh"
        workspace=$temporary/live-output
        spec='{"output_mib":1}'
        output_init
        mkfifo "$workspace/pipe"
        capture_output "$workspace/captured" <"$workspace/pipe" &
        reader=$!
        exec 6>"$workspace/pipe"
        printf 'visible while the writer is still running\n' >&6
        until=$((SECONDS+3))
        until [[ -s $workspace/captured ]]; do
            ((SECONDS < until)) || die 'bounded log capture delayed a short write until EOF'
            sleep 0.05
        done
        exec 6>&-
        wait "$reader"
    )
    record 'bounded logs expose short writes before the producer exits'
    spec=$(ci _capture --root "$root" --command true)
    name=$(jq -r .id <<<"$spec")
    export ACACIA_INPUT=$CI_STATE/runs/$name/input ACACIA_RESULTS=$CI_STATE/runs/$name/results ACACIA_WORKSPACE=$temporary/tampered-workspace
    printf tampered >>"$ACACIA_INPUT/source.tar"
    reject worker
    result=("$ACACIA_RESULTS"/*/result.json)
    check jq -e '.outcome == "infrastructure-failed"' "${result[0]}"
    check test ! -e "$ACACIA_WORKSPACE/source"
    record 'worker rejects changed input before extraction'
    reject ci cleanup "$name"
    jq -n '{terminal:true,files:[],outcome:"passed"}' >"$CI_STATE/runs/$name/retained.json"
    reject ci cleanup "$name"
    record 'cleanup refuses missing or changed retained evidence'
    ci _test-runtime
    record 'unknown container state retains capacity, a failed listing is not absence, and cleanup recovers after confirmed absence'
    ci _test-controller
    record 'draining and bounded host operations preserve independent progress and reservations'
    ci _test-orphans
    record 'owned orphan Pods settle only after termination and API-confirmed removal'
    ci _test-staging
    record 'concurrent stages reserve their verifier capacity and worker slots atomically'
    ci _test-stage-recovery
    record 'staging resumes across preparation, admission, deployment and cleanup checkpoints'
    ci _test-launch
    record 'launch rejection settles while transient errors and lost responses reconcile safely'
    ci _test-worker-liveness "$root" "$temporary/liveness"
    record 'worker supervision bounds inherited pipes and finalization while preserving command failures'
    ci _test-benchmark-status "$root" "$temporary/benchmark-status"
    record 'benchmark inconclusiveness retains exit 3 and a bound marker while unrelated or stale exit 3 fails'
    printf '%s checks passed\n' "$passed"


[private]
_test-benchmark-status root temporary:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    root=$1; temporary=$2
    mkdir -p "$temporary"
    worker() { ACACIA_CONTRACT=$(jq -r .input_sha256 "$ACACIA_INPUT/../contract.json") ci _worker; }
    check() { "$@" >/dev/null || die "assertion failed: $*"; }
    reject() { if ( "$@" ) >"$temporary/rejected.log" 2>&1; then die "unexpected success: $*"; fi; }
    command=$(cat <<'COMMAND'
    mode=$1
    if [[ $mode == missing ]]; then exit 3; fi
    if [[ $mode == stale && -f $ACACIA_WORKSPACE/old-benchmark-status.json ]]; then
        cp "$ACACIA_WORKSPACE/old-benchmark-status.json" "$ACACIA_BENCH_STATUS_FILE"
        exit 3
    fi
    token=$ACACIA_BENCH_STATUS_TOKEN; tool=acacia-bench; action=compare; schema=$2; status=inconclusive; code=3
    if [[ $mode == wrong-token ]]; then
        token=another-command
    elif [[ $mode == wrong-tool ]]; then
        tool=another-tool
    elif [[ $mode == wrong-action ]]; then
        action=check
    elif [[ $mode == wrong-schema ]]; then
        schema=$((schema + 1))
    elif [[ $mode == completed ]]; then
        status=completed
        code=0
    fi
    jq -n --arg token "$token" --arg tool "$tool" --arg action "$action" --argjson schema "$schema" --arg status "$status" \
        '{schema:$schema,tool:$tool,action:$action,token:$token,status:$status}' >"$ACACIA_BENCH_STATUS_FILE"
    if [[ $mode == stale ]]; then cp "$ACACIA_BENCH_STATUS_FILE" "$ACACIA_WORKSPACE/old-benchmark-status.json"; fi
    exit "$code"
    COMMAND
    )
    for mode in valid missing stale wrong-token wrong-tool wrong-action wrong-schema completed; do
        iterations=1
        [[ $mode != stale ]] || iterations=2
        spec=$(ci _capture --root "$root" --iterations "$iterations" --command bash -c "$command" -- "$mode" "$CI_BENCH_STATUS_SCHEMA")
        name=$(jq -r .id <<<"$spec")
        export ACACIA_INPUT=$CI_STATE/runs/$name/input ACACIA_RESULTS=$CI_STATE/runs/$name/results ACACIA_WORKSPACE=$temporary/$mode
        if [[ $mode == valid || $mode == completed ]]; then worker; else reject worker; fi
        result=("$ACACIA_RESULTS"/*/result.json)
        if [[ $mode == valid ]]; then
            check jq -e '.outcome == "passed" and .metrics[0].exit_code == 3 and .metrics[0].benchmark_status == "inconclusive" and (.metrics[0].benchmark_advisory | contains("INCONCLUSIVE"))' "${result[0]}"
            check grep -q 'INCONCLUSIVE' "${result[0]%/result.json}/benchmark-advisory.log"
            check jq -e -L "$CI_RECIPES" --argjson spec "$spec" --arg contract "$(jq -r .input_sha256 "$ACACIA_INPUT/../contract.json")" 'include "evidence"; valid_attempt($spec;$contract;.attempt)' "${result[0]}"
        elif [[ $mode == completed ]]; then
            check jq -e '.outcome == "passed" and .metrics[0].exit_code == 0 and .metrics[0].benchmark_status == "completed"' "${result[0]}"
        elif [[ $mode == stale ]]; then
            check jq -e '.outcome == "failed" and (.metrics | length) == 2 and .metrics[0].exit_code == 3 and .metrics[0].benchmark_status == "inconclusive" and .metrics[1].exit_code == 3 and .metrics[1].command_outcome == "failed" and .metrics[1].benchmark_status == null' "${result[0]}"
        else
            check jq -e '.outcome == "failed" and .metrics[0].exit_code == 3 and .metrics[0].command_outcome == "failed" and .metrics[0].benchmark_status == null' "${result[0]}"
        fi
    done
