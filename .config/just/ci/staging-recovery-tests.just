[private]
_test-stage-recovery:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    temporary=$(mktemp -d)
    export ACACIA_CI_STATE=$temporary/state CI_STAGE_FIXTURE=$temporary/runtime CI_STAGE_CUT=none
    CI_STATE=$ACACIA_CI_STATE
    cleanup() {
        for lock in "$CI_STATE"/runs/*/.reconcile.lock; do flock -w 15 "$lock" true || true; done
        rm -rf "$temporary"
    }
    trap cleanup EXIT
    mkdir -p "$temporary/bin" "$temporary/source" "$CI_STATE" "$CI_STAGE_FIXTURE"
    git init --quiet --template= "$temporary/source"
    git -C "$temporary/source" -c user.name=fixture -c user.email=fixture@example.invalid commit --quiet --allow-empty -m fixture
    atomic "$CI_STATE/config.json" jq -n '{owner:"fixture",cluster:"fixture",namespace:"workers",kubeconfig:"fixture",workers:2,worker_cpus:2,worker_memory_mib:2048,worker_disk_mib:1024}'
    atomic "$CI_STATE/worker-image.json" jq -n '{reference:("worker@sha256:"+("a"*64))}'
    atomic "$temporary/published.json" jq -n '{complete:true,platform:"linux/amd64",revision:("a"*40),images:[{variant:"rust",passed:true,reference:("server@sha256:"+("a"*64)),image_id:("sha256:"+("b"*64))}]}'
    cat >"$temporary/bin/sync" <<'SH'
    #!/usr/bin/env bash
    set -eu
    # A filesystem flush would wait for unrelated workers under admission.
    [[ $# == 1 && $1 != -* ]] || { echo 'staging must flush only its own input' >&2; exit 1; }
    exec /usr/bin/sync "$@"
    SH
    cat >"$temporary/bin/mv" <<'SH'
    #!/usr/bin/env bash
    set -eu
    /usr/bin/mv "$@"
    destination=${*: -1}
    point=${destination##*/}
    if [[ $point == result.json && $destination != */stages/* ]]; then point=worker-result; fi
    if [[ $point == stage.json ]]; then point=$(jq -r .phase "$destination"); fi
    if [[ $point == "$CI_STAGE_CUT" && ! -f $CI_STAGE_FIXTURE/interrupted ]]; then touch "$CI_STAGE_FIXTURE/interrupted"; exit 1; fi
    SH
    cat >"$temporary/bin/kubectl" <<'SH'
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    source "$CI_RECIPES/fixture.sh"
    cut_after() { if [[ $CI_STAGE_CUT == "$1" && ! -f $CI_STAGE_FIXTURE/interrupted ]]; then touch "$CI_STAGE_FIXTURE/interrupted"; exit 1; fi; }
    while [[ $1 == --* ]]; do case $1 in --kubeconfig|--context) shift 2 ;; *) shift ;; esac; done
    namespace=
    args=("$@")
    for ((i=0;i<$#;i++)); do [[ ${args[i]} != -n ]] || namespace=${args[i+1]}; done
    case "$1 $2" in
        'create --dry-run=client')
            if [[ $* == *deployment.yaml* ]]; then
                jq -n '{kind:"Deployment",metadata:{name:"acacia-server"},spec:{template:{spec:{containers:[{}]}}}}'
                cut_after deployment-created
            else jq -n '{kind:"Service",metadata:{name:"acacia-server"},spec:{ports:[{port:8080,nodePort:30080}]}}'; cut_after service-created; fi ;;
        'create -f')
            name=$(jq -r .metadata.name "$3")
            jq '.metadata.uid="job-fixture" | .status={succeeded:1,conditions:[{type:"Complete",status:"True"}]}' "$3" >"$CI_STAGE_FIXTURE/$name.job"
            fixture_result "$name"
            cut_after job-created ;;
        'get job') [[ ! -f $CI_STAGE_FIXTURE/$3.job ]] || cat "$CI_STAGE_FIXTURE/$3.job" ;;
        'get namespace') [[ ! -f $CI_STAGE_FIXTURE/$3.namespace ]] || echo '{"metadata":{"labels":{"acacia.ci.owner":"fixture"}}}' ;;
        'get pods')
            if [[ $namespace == workers ]]; then
                name=${*: -3:1}; name=${name#acacia.ci.run=}
                if [[ -f $CI_STAGE_FIXTURE/$name.job ]]; then jq -n --arg name "$name" '{items:[{metadata:{name:"worker-pod",uid:"attempt",labels:{"acacia.ci.owner":"fixture","acacia.ci.run":$name}},status:{phase:"Succeeded"}}]}'
                else echo '{"items":[]}'; fi
            else jq -n '{items:[{metadata:{name:"server"},status:{phase:"Running",podIP:"10.0.0.2",containerStatuses:[{imageID:("server@sha256:"+("a"*64)),state:{running:{}}}]}}]}'; fi ;;
        'apply -f')
            if [[ $3 == - ]]; then
                object=$(cat); kind=$(jq -r .kind <<<"$object")
                [[ $kind != Namespace ]] || touch "$CI_STAGE_FIXTURE/$(jq -r .metadata.name <<<"$object").namespace"
                cut_after "$kind"
            else jq -e '.kind=="List" and [.items[].kind]==["Deployment","Service"]' "$3" >/dev/null; cut_after applied; fi ;;
        'delete job') rm -f "$CI_STAGE_FIXTURE/$3.job" ;;
        'delete namespace') rm -f "$CI_STAGE_FIXTURE/$3.namespace"; cut_after namespace-deleted ;;
        'get events'|'get pods,services,deployments') echo '{"items":[]}' ;;
        'logs worker-pod'|'logs deployment/acacia-server'|'rollout status') : ;;
        *) echo "unexpected staging fixture call: $*" >&2; exit 1 ;;
    esac
    SH
    chmod +x "$temporary/bin/"*
    export PATH="$temporary/bin:$PATH"
    for point in Namespace ResourceQuota deployment-created service-created manifests.json prepared.json applied deployed running-pod.json spec.json result.json verified namespace-deleted cleaned incomplete-input; do
        CI_STAGE_CUT=none
        rm -f "$CI_STAGE_FIXTURE/interrupted"
        name=$(ci _stage-reserve "$temporary/published.json" rust "$temporary/source")
        directory=$CI_STATE/stages/$name
        test_run=$(jq -r .test_run "$directory/stage.json")
        if [[ $point == incomplete-input ]]; then
            mkdir -p "$CI_STATE/runs/$test_run/input"
            printf '{}' >"$CI_STATE/runs/$test_run/input/spec.json"
        else
            CI_STAGE_CUT=$point
            if ci stage-resume "$name" >"$temporary/resume.out" 2>"$temporary/resume.err"; then die "interruption did not reach $point"; fi
            [[ -f $CI_STAGE_FIXTURE/interrupted ]] || { cat "$temporary/resume.err" >&2; die "checkpoint not reached: $point"; }
        fi
        CI_STAGE_CUT=none
        ci stage-resume "$name" >"$temporary/resume.out" 2>"$temporary/resume.err" || { cat "$temporary/resume.err" >&2; die "resume failed after $point"; }
        jq -e '.phase=="cleaned"' "$directory/stage.json" >/dev/null
        jq -e '.outcome=="passed"' "$directory/result.json" >/dev/null
        [[ ! -f $CI_STAGE_FIXTURE/$name.namespace && -f $CI_STATE/runs/$test_run/cleaned.json ]]
    done
