# Reconnect to a recorded run; finished runs are never executed again.
[group("runs")]
resume run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    exec 8>"$CI_STATE/.admission.lock"
    flock -w 60 8
    [[ ! -f $CI_STATE/draining.json ]] || die "infrastructure is draining; use up before admitting work"
    if [[ ! -f $CI_RUN/retained.json && ! -f $CI_RUN/cancelled.json ]]; then
        jq -n --arg id "$1" '{id:$id}' | atomic "$CI_RUN/queued.json"
    fi
    flock -u 8
    ci _start
    ci _launch "$1"
    ci status "$1"

[private]
_available name cpus memory:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    if [[ -f $CI_STATE/draining.json ]]; then echo false; exit 0; fi
    name_check "$1"
    exec 5>"$CI_STATE/.benchmark.lock"
    if ! flock -n 5; then
        reservation=$(jq -r '.token // ""' "$CI_STATE/benchmark-reservation.json" 2>/dev/null) || reservation=
        run_token=$(jq -r '.benchmark_reservation // ""' "$CI_STATE/runs/$1/input/spec.json" 2>/dev/null) || run_token=
        if [[ -z $reservation || $reservation != "$run_token" ]]; then echo false; exit 0; fi
    fi
    cpu=0; memory=0; count=0
    reserved_tests=()
    for path in "$CI_STATE"/stages/*/stage.json; do
        [[ $(jq -r .phase "$path") != cleaned ]] || continue
        test_run=$(jq -r .test_run "$path")
        reserved_tests+=("$test_run")
        cpu=$((cpu+2)); memory=$((memory+1536)); count=$((count+1))
        # The verifier spends its own reserved allocation; other callers
        # must leave the entire compound reservation available to it.
        if [[ $test_run == "$1" ]]; then cpu=$((cpu-1)); memory=$((memory-1024)); count=$((count-1)); fi
    done
    for path in "$CI_STATE"/runs/*/input/spec.json; do
        [[ $(jq -r .id "$path") != "$1" ]] || continue
        [[ ! -f ${path%/input/spec.json}/cleaned.json ]] || continue
        reserved=false
        for test_run in "${reserved_tests[@]}"; do [[ $(jq -r .id "$path") != "$test_run" ]] || reserved=true; done
        $reserved && continue
        # Runtime operations must never occur under the admission lock.
        # Intent is persisted before submitting, and cleanup releases it.
        pending=false
        [[ ! -f ${path%/input/spec.json}/launch.json ]] || pending=$(jq .pending "${path%/input/spec.json}/launch.json")
        if [[ $pending == true || -f ${path%/input/spec.json}/submitted.json ]]; then
            cpu=$((cpu + $(jq -r .cpus "$path")))
            memory=$((memory + $(jq -r .memory_mib "$path")))
            count=$((count+1))
        fi
    done
    if ((count < CI_WORKERS && cpu + $2 <= CI_CPUS && memory + $3 <= CI_MEMORY_MIB)); then echo true; else echo false; fi

[private]
_job run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    mkdir -p "$CI_STATE/bench"
    # The worker's bootstrap execs into just, which reaps only its own children. A shared
    # process namespace makes the pod's pause process PID 1, so orphans that exit are reaped
    # as --init reaps them in the container backend; their zombies would otherwise keep a
    # finished command's process group alive.
    jq -n --argjson worker "$(worker_spec kubernetes)" \
        --arg gpu "$CI_GPU_RESOURCE" --argjson c "$CI_CONFIG" --argjson s "$CI_SPEC" '
      ($worker.caches) as $caches |
      {"acacia.ci.owner":$c.owner,"acacia.ci.run":$s.id} as $labels |
      {cpu:($worker.cpus|tostring),memory:"\($worker.memory_mib)Mi","ephemeral-storage":"\($s.disk_mib)Mi"} as $resources |
      ([{name:"input",mountPath:"/input",readOnly:true},{name:"results",mountPath:"/results"},
        {name:"workspace",mountPath:"/workspace"},{name:"home",mountPath:"/root"},
        {name:"bench",mountPath:"/root/.local/state/acacia/bench"},
        {name:"runtime",mountPath:"/run"},{name:"tmp",mountPath:"/tmp"},{name:"vartmp",mountPath:"/var/tmp"},
        {name:"output",mountPath:"/output"}] + ($caches|to_entries|map({name:.key,mountPath:.value}))) as $mounts |
      ($resources + (if (($c.gpu_render_nodes // []) | length) > 0 or $c.gpu_udmabuf == true then {($gpu):"1"} else {} end)) as $worker_resources |
      {readOnlyRootFilesystem:true,allowPrivilegeEscalation:false} as $security |
      {apiVersion:"batch/v1",kind:"Job",metadata:{name:$s.id,namespace:$c.namespace,labels:$labels},
       spec:{backoffLimit:0,activeDeadlineSeconds:($s.deadline+60),template:{metadata:{labels:$labels},spec:{
        restartPolicy:"Never",automountServiceAccountToken:false,shareProcessNamespace:true,terminationGracePeriodSeconds:30,nodeSelector:{"kubernetes.io/arch":"amd64"},
        initContainers:[{name:"seed-home",image:$s.image,imagePullPolicy:"IfNotPresent",command:["sh","-c","cp -a /root/. /worker-home/"],
          volumeMounts:[{name:"home",mountPath:"/worker-home"}],resources:{requests:$resources,limits:$resources},securityContext:$security}] +
          (if $s.android then [{name:"android",image:$s.android.image,imagePullPolicy:"IfNotPresent",restartPolicy:"Always",
            env:[{name:"ACACIA_ANDROID_CPUS",value:($s.android.cpus|tostring)}],
            resources:({cpu:($s.android.cpus|tostring),memory:"\($s.android.memory_mib)Mi","acacia.ci/kvm":"1"} | {requests:.,limits:.}),
            securityContext:{allowPrivilegeEscalation:false}}] else [] end),
        containers:[{name:"worker",image:$s.image,imagePullPolicy:"IfNotPresent",workingDir:"/input",volumeMounts:$mounts,
          command:$worker.command,
          resources:{requests:$worker_resources,limits:$worker_resources},securityContext:$security,
          env:($worker.env | to_entries | map({name:.key,value:.value})) +
            [{name:"ACACIA_ATTEMPT",valueFrom:{fieldRef:{fieldPath:"metadata.uid"}}}]}],
        volumes:(["input","results"]|map({name:.,hostPath:{path:"/acacia-ci/runs/\($s.id)/\(.)",type:"Directory"}})) +
          ($caches|to_entries|map({name:.key,hostPath:{path:"/acacia-ci/caches/\(.key)",type:"Directory"}})) +
          [{name:"bench",hostPath:{path:"/acacia-ci/bench",type:"Directory"}}] +
          (["workspace","home","runtime","tmp","vartmp"]|map({name:.,emptyDir:{sizeLimit:"\($s.disk_mib)Mi"}})) +
          [{name:"output",emptyDir:{medium:"Memory",sizeLimit:"\($s.output_mib // 64)Mi"}}]}}}}'

[private]
_container run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    mkdir -p "$CI_STATE/bench"
    worker_spec_data=$(worker_spec container)
    cpus=$(jq -r .cpus <<<"$CI_SPEC")
    devices=()
    [[ ! -d /dev/dri ]] || devices+=(--device /dev/dri --annotation run.oci.keep_original_groups=1)
    [[ ! -c /dev/udmabuf ]] || devices+=(--device /dev/udmabuf --annotation run.oci.keep_original_groups=1)
    caches=()
    while IFS=$'\t' read -r name path; do caches+=(--volume "$CI_STATE/caches/$name:$path"); done < <(jq -r '.caches | to_entries[] | [.key, .value] | @tsv' <<<"$worker_spec_data")
    build_env=()
    while IFS= read -r -d '' binding; do build_env+=(--env "$binding"); done < <(jq -j '.env | to_entries[] | .key + "=" + .value + "\u0000"' <<<"$worker_spec_data")
    mapfile -t worker_command < <(jq -r '.command[]' <<<"$worker_spec_data")
    # timeout kills the worker a minute past the deadline, and the container
    # ends with it. just runs shebang recipes from XDG_RUNTIME_DIR under /run,
    # which docker would mount noexec. Podman's default 2048 pids count threads,
    # which an 8-CPU build exceeds, so the pids limit is off as in containers/fedora/run.
    engine run -d --init --name "$1" --label "acacia.ci.owner=$CI_OWNER" --network kind --pids-limit=-1 \
        --cpus "$cpus" --memory "$(jq -r .memory_mib <<<"$CI_SPEC")m" \
        --read-only --security-opt no-new-privileges --security-opt label=disable "${devices[@]}" --volume /root --volume /tmp --volume /var/tmp --volume /workspace --tmpfs /run:rw,nosuid,nodev,exec \
        --tmpfs "/output:size=$(jq -r '.output_mib // 64' <<<"$CI_SPEC")m" \
        --volume "$CI_STATE/bench:/root/.local/state/acacia/bench" \
        --volume "$CI_RUN/input:/input:ro" --volume "$CI_RUN/results:/results" "${caches[@]}" --env "ACACIA_ATTEMPT=$(jq -r .execution_attempt "$CI_RUN/launch.json")" \
        "${build_env[@]}" --workdir /input "$(jq -r .image <<<"$CI_SPEC")" \
        timeout --signal=KILL "$(jq '.deadline+60' <<<"$CI_SPEC")" "${worker_command[@]}"

[private]
_start:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    exec 8>"$CI_STATE/.admission.lock"
    flock -w 60 8
    [[ ! -f $CI_STATE/draining.json ]] || exit 0
    rm -f "$CI_STATE/.coordinator-stop"
    # The coordinator lock selects one owner even when submitters race.
    nohup setsid just --tempdir /tmp --justfile "$CI_RECIPES/mod.just" _coordinate </dev/null >>"$CI_STATE/coordinator.log" 2>&1 6>&- 7>&- 8>&- 9>&- &

[private]
_coordinate:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    exec 7>"$CI_STATE/.coordinator.lock"
    flock -n 7 || exit 0
    while [[ ! -f $CI_STATE/.coordinator-stop ]]; do
        pending=false
        for path in "$CI_STATE"/runs/*/input/spec.json; do
            directory=${path%/input/spec.json}
            [[ ! -f $directory/cleaned.json ]] || continue
            [[ -f $directory/queued.json || -f $directory/submitted.json ]] || continue
            name=$(jq -r .id "$path")
            pending=true
            ci _reconcile "$name" &
        done
        jq -n --argjson pid "$$" --argjson checked_at "$(now)" --argjson pending "$pending" '{pid:$pid,checked_at:$checked_at,pending:$pending}' | atomic "$CI_STATE/coordinator.json"
        if $pending; then sleep 1; else sleep 3; fi
    done
    wait

# The coordinator never waits for a run's external calls or lifecycle locks.
# One reconciler owns each run; busy runs do not block unrelated admissions.
[private]
_reconcile run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    exec 7>"$CI_RUN/.reconcile.lock"
    flock -n 7 || exit 0
    [[ ! -f $CI_RUN/cleaned.json ]] || exit 0
    state=$(ci status "$1") || exit 0
    if [[ $(jq -r .terminal <<<"$state") == true ]]; then
        ci collect "$1" >/dev/null
        ci cleanup "$1" >/dev/null
    elif [[ -f $CI_RUN/cancelled.json && $(jq -r .outcome <<<"$state") != unknown ]]; then ci cancel "$1" >/dev/null
    elif [[ $(jq -r .outcome <<<"$state") == queued || -f $CI_RUN/launch.json && ! -f $CI_RUN/submitted.json ]]; then ci _launch "$1"; fi

# Wait until all submitted runs have retained their evidence and been cleaned.
[group("runs")]
drain:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; ci _start
    while :; do
        pending=false
        for path in "$CI_STATE"/runs/*/input/spec.json; do
            directory=${path%/input/spec.json}
            if [[ ! -f $directory/cleaned.json && ( -f $directory/queued.json || -f $directory/submitted.json ) ]]; then pending=true; fi
        done
        $pending || break
        sleep 1
    done
