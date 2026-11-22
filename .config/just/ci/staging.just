# Usage: just ci stage RECEIPT --variant NAME [--root PATH]
# Deploy a passing published image by digest and verify disposable staging.
[group("staging")]
stage receipt *args:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    receipt=$(realpath "$1"); shift; variant=; root=$PWD
    while (($#)); do
        case $1 in
            --variant) variant=${2:?}; shift 2 ;;
            --root) root=$(realpath "${2:?}"); shift 2 ;;
            *) die "unknown stage option: $1" ;;
        esac
    done
    [[ -n $variant ]] || die "stage requires --variant"
    name=$(ci _stage-reserve "$receipt" "$variant" "$root")
    ci stage-resume "$name"

[private]
_stage-reserve receipt variant root:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    receipt=$1; root=$3
    image=$(ci _approved "$receipt" "$2")
    # Reserve the server, verifier, and verifier slot as one admission unit.
    ((CI_CPUS >= 2 && CI_MEMORY_MIB >= 1536 && CI_WORKERS >= 1)) || die "staging needs 2 CPUs, 1536 MiB and one verifier slot"
    name=$(identity stage); directory=$CI_STATE/stages/$name
    exec 8>"$CI_STATE/.admission.lock"
    flock -w 60 8
    available=$(ci _available "$name" 2 1536)
    [[ $available == true ]] || die "no staging resource budget is available"
    mkdir -p "$directory"
    trap 'rm -rf -- "$directory"' EXIT
    atomic "$directory/published.json" cat "$receipt"
    image=$(ci _approved "$directory/published.json" "$2")
    mkdir "$directory/input"
    base=$CI_RECIPES/../../../containers/kubernetes/base
    # Admission must not wait for other workers' filesystem writes.
    for file in deployment service; do
        cp "$base/$file.yaml" "$directory/input/$file.yaml"
        sync "$directory/input/$file.yaml"
    done
    sync "$directory/input"
    jq -n --arg id "$name" --arg owner "$CI_OWNER" --argjson image "$image" --arg hash "$(digest "$directory/published.json")" \
        --arg deployment "$(digest "$directory/input/deployment.yaml")" --arg service "$(digest "$directory/input/service.yaml")" \
        --arg root "$(realpath "$root")" --arg revision "$(git -C "$root" rev-parse HEAD)" --arg worker "$(jq -r .reference "$CI_STATE/worker-image.json")" --arg test "$(identity)" \
        '{id:$id,owner:$owner,image:$image,receipt_sha256:$hash,templates:{deployment:$deployment,service:$service},root:$root,revision:$revision,worker_image:$worker,test_run:$test,phase:"created",reservation:{cpus:2,memory_mib:1536,runs:1}}' | atomic "$directory/stage.json"
    trap - EXIT
    flock -u 8
    printf '%s\n' "$name"

[private]
_approved receipt variant:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    jq -e --arg variant "$2" '
      if .complete != true or .platform != "linux/amd64" or ((.revision // "") | test("^[a-f0-9]{40}$") | not)
      then error("staging requires a complete published linux/amd64 receipt with a revision") else . end |
      [.images[] | select(.variant == $variant)] |
      if length != 1 or .[0].passed != true then error("select exactly one passing variant") else .[0] end |
      if ((.reference // "") | test("^[^[:space:]@]+@sha256:[a-f0-9]{64}$")) and ((.image_id // "") | test("^sha256:[a-f0-9]{64}$"))
      then . else error("staging requires an immutable image reference and tested identity") end' "$1"

# Reconnect to an interrupted staging deployment, verification or cleanup.
[group("staging")]
stage-resume stage:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; name_check "$1"
    name=$1; directory=$CI_STATE/stages/$name
    [[ -f $directory/stage.json ]] || die "unknown stage: $name"
    exec 9>"$directory/.stage.lock"
    flock -w 60 9
    stage=$(cat "$directory/stage.json")
    owned "$(jq -r .owner <<<"$stage")"
    test_run=$(jq -r .test_run <<<"$stage")
    if [[ $(jq -r .phase <<<"$stage") == verified ]]; then
        [[ ! -f $CI_STATE/runs/$test_run/retained.json ]] || ci cleanup "$test_run" >/dev/null
        ci _stage-cleanup "$name"
    fi
    if [[ $(jq -r .phase "$directory/stage.json") == cleaned ]]; then
        cat "$directory/result.json"
        [[ $(jq -r .outcome "$directory/result.json") == passed ]]
        exit
    fi
    [[ ! -f $directory/cancelled.json ]] || die "staging cancellation pending; complete it with stage-cancel"
    jq -e '.reservation == {cpus:2,memory_mib:1536,runs:1}' <<<"$stage" >/dev/null || die "stage has no compound reservation; cancel it and submit a new stage"
    current=$(kube get namespace "$name" -o json --ignore-not-found)
    [[ -z $current ]] || owned "$(jq -r '.metadata.labels["acacia.ci.owner"]' <<<"$current")"
    jq -n --arg name "$name" --arg owner "$CI_OWNER" '{apiVersion:"v1",kind:"Namespace",metadata:{name:$name,labels:{"acacia.ci.owner":$owner}}}' | kube apply -f - >&2
    jq -n --arg name "$name" '{apiVersion:"v1",kind:"ResourceQuota",metadata:{name:"staging",namespace:$name},spec:{hard:{"limits.cpu":"1","limits.memory":"512Mi",pods:"1"}}}' | kube apply -f - >&2
    ci _stage-prepare "$name"
    kube apply -f "$directory/manifests.json" >&2
    jq '.phase="deployed"' <<<"$stage" | atomic "$directory/stage.json"
    deadline=$((SECONDS+180)); pod=null
    while ((SECONDS < deadline)); do
        [[ ! -f $directory/cancelled.json ]] || die "staging cancellation requested"
        pods=$(kube get pods -n "$name" -o json)
        pod=$(jq '[.items[] | select(.status.podIP and .status.containerStatuses[0].state.running)][0] // null' <<<"$pods")
        [[ $pod == null ]] || break
        sleep 1
    done
    if [[ $pod == null ]]; then printf '%s\n' "$pods" | atomic "$directory/startup-failure.json"; die "staging server did not start; evidence retained in $directory"; fi
    actual=$(jq -r '.status.containerStatuses[0].imageID' <<<"$pod")
    reference=$(jq -r .image.reference <<<"$stage"); image_id=$(jq -r .image.image_id <<<"$stage")
    [[ $actual == *"${reference##*@}" || $actual == *"$image_id" ]] || die "staging runtime image differs from receipt: $actual"
    printf '%s\n' "$pod" | atomic "$directory/running-pod.json"
    source "$CI_RECIPES/inputs.sh"
    if [[ -d $CI_STATE/runs/$test_run ]] && ! input_check "$CI_STATE/runs/$test_run/input" "$(jq -r .input_sha256 "$CI_STATE/runs/$test_run/contract.json" 2>/dev/null)"; then
        for record in queued submitted launch; do [[ ! -f $CI_STATE/runs/$test_run/$record.json ]] || die "submitted staging verifier input is invalid"; done
        rm -rf -- "$CI_STATE/runs/$test_run"
    fi
    if [[ ! -f $CI_STATE/runs/$test_run/contract.json ]]; then
        ci _capture --name "$test_run" --root "$(jq -r .root <<<"$stage")" --revision "$(jq -r .revision <<<"$stage")" \
            --image "$(jq -r .worker_image <<<"$stage")" --cpus 1 --memory-mib 1024 --deadline 300 --command \
            just --tempdir /tmp --justfile /input/recipes/mod.just _stage-probe "http://$(jq -r .status.podIP <<<"$pod"):8080" "http://acacia-server.$name.svc.cluster.local:8080" >/dev/null
    fi
    [[ ! -f $directory/cancelled.json ]] || die "staging cancellation requested"
    ci resume "$test_run" >/dev/null
    result=$(ci wait "$test_run" --timeout 600) || true
    [[ $(jq -r .terminal <<<"$result") == true ]] || die "staging test interrupted; reconnect with stage-resume"
    if [[ $(jq -r .outcome <<<"$result") == passed ]]; then kube rollout status deployment/acacia-server -n "$name" --timeout=60s >&2; fi
    ci _stage-evidence "$name"
    jq -n --argjson stage "$stage" --argjson result "$result" --arg actual "$actual" --argjson completed_at "$(now)" \
        '{id:$stage.id,outcome:$result.outcome,image:$stage.image,receipt_sha256:$stage.receipt_sha256,test_run:$stage.test_run,actual_image:$actual,completed_at:$completed_at}' | atomic "$directory/result.json"
    jq '.phase="verified"' "$directory/stage.json" | atomic "$directory/stage.json"
    ci cleanup "$test_run" >/dev/null
    ci _stage-cleanup "$name"
    cat "$directory/result.json"
    [[ $(jq -r .outcome "$directory/result.json") == passed ]]

[private]
_stage-evidence stage:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; name_check "$1"
    directory=$CI_STATE/stages/$1
    current=$(kube get namespace "$1" -o json --ignore-not-found)
    if [[ -n $current ]]; then
        owned "$(jq -r '.metadata.labels["acacia.ci.owner"]' <<<"$current")"
        retained_log "$directory/server.log" kube logs deployment/acacia-server -n "$1" || true
        atomic "$directory/resources.json" kube get pods,services,deployments -n "$1" -o json
    fi

[private]
_stage-cleanup stage:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; name_check "$1"
    directory=$CI_STATE/stages/$1
    [[ -f $directory/result.json ]] || die "retain staging evidence before cleanup"
    current=$(kube get namespace "$1" -o json --ignore-not-found)
    if [[ -n $current ]]; then
        owned "$(jq -r '.metadata.labels["acacia.ci.owner"]' <<<"$current")"
        kube delete namespace "$1" --wait=true --timeout=90s >&2
    fi
    jq '.phase="cleaned"' "$directory/stage.json" | atomic "$directory/stage.json"

# Cancel staging startup or its test, retain evidence, and remove the namespace.
[group("staging")]
stage-cancel stage:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; name_check "$1"
    name=$1; directory=$CI_STATE/stages/$name
    stage=$(cat "$directory/stage.json")
    owned "$(jq -r .owner <<<"$stage")"
    test_run=$(jq -r .test_run <<<"$stage")
    if [[ $(jq -r .phase <<<"$stage") != cleaned ]]; then
        jq -n --argjson requested_at "$(now)" '{requested_at:$requested_at}' | atomic "$directory/cancelled.json"
        [[ ! -f $CI_STATE/runs/$test_run/input/spec.json ]] || ci cancel "$test_run" >/dev/null
    fi
    exec 9>"$directory/.stage.lock"
    flock -w 60 9
    if [[ $(jq -r .phase "$directory/stage.json") == cleaned ]]; then cat "$directory/result.json"; exit 0; fi
    if [[ -f $CI_STATE/runs/$test_run/input/spec.json ]]; then
        ci cancel "$test_run" >/dev/null
        ci wait "$test_run" --timeout 120 >/dev/null || true
        ci cleanup "$test_run" >/dev/null
    fi
    ci _stage-evidence "$name"
    jq '{id:.id,outcome:"cancelled",image:.image,receipt_sha256:.receipt_sha256,test_run:.test_run}' <<<"$stage" | atomic "$directory/result.json"
    jq '.phase="verified"' "$directory/stage.json" | atomic "$directory/stage.json"
    ci _stage-cleanup "$name"
    cat "$directory/result.json"
