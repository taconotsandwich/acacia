[private]
_test-evidence:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    source "$CI_RECIPES/fixture.sh"
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    mkdir "$temporary/bin"
    export CI_EVIDENCE_FIXTURE CI_EVIDENCE_MODE=normal CI_EVIDENCE_FAULT=none
    cat >"$temporary/bin/runtime" <<'SH'
    #!/usr/bin/env bash
    set -eu
    publish() {
        if [[ $CI_EVIDENCE_MODE == during ]]; then
            mkdir -p "$ACACIA_CI_STATE/runs/worker/results/attempt"
            cp "$CI_EVIDENCE_FIXTURE/published/"*.json "$ACACIA_CI_STATE/runs/worker/results/attempt/"
        fi
    }
    if [[ ${0##*/} != kubectl ]]; then
        case "$1 $2" in
            'container ls') [[ -f $CI_EVIDENCE_FIXTURE/removed ]] || printf '%s\n' "${5#name=}" ;;
            'container inspect') publish; jq -n --arg mode "$CI_EVIDENCE_MODE" '[{Id:(if $mode=="replaced" then "replacement" else "container-fixture" end),Config:{Env:["ACACIA_ATTEMPT=attempt"],Labels:{"acacia.ci.owner":"fixture"}},State:{Status:"exited",Running:false,ExitCode:0}}]' ;;
            'logs worker') : ;;
            'rm --volumes') touch "$CI_EVIDENCE_FIXTURE/removed" ;;
            *) exit 125 ;;
        esac
        exit
    fi
    while [[ $1 == --* ]]; do case $1 in --kubeconfig|--context) shift 2 ;; *) shift ;; esac; done
    case "$1 $2" in
        'get job') publish; jq -n --arg mode "$CI_EVIDENCE_MODE" '{metadata:{uid:(if $mode=="replaced" then "replacement" else "job-fixture" end),labels:{"acacia.ci.owner":"fixture"}},status:{succeeded:1,conditions:[{type:"Complete",status:"True"}]}}' ;;
        'get pods') jq -n '{items:[{metadata:{name:"pod",uid:"attempt",labels:{"acacia.ci.owner":"fixture","acacia.ci.run":"worker"}},status:{phase:"Succeeded"}}]}' ;;
        'get events') echo '{"items":[]}' ;;
        'logs pod') : ;;
        *) exit 1 ;;
    esac
    SH
    engine_stub "$temporary/bin/runtime"
    ln -s runtime "$temporary/bin/kubectl"
    for operation in find sha256sum stat; do
        executable=$(command -v "$operation")
        printf '#!/usr/bin/env bash\nif [[ $CI_EVIDENCE_FAULT == %q && $* == *"/results"* ]]; then echo injected >&2; exit 1; fi\nexec %q "$@"\n' "$operation" "$executable" >"$temporary/bin/$operation"
        chmod +x "$temporary/bin/$operation"
    done
    export PATH="$temporary/bin:$PATH"
    fixture() {
        export ACACIA_CI_STATE=$temporary/$1/state CI_EVIDENCE_FIXTURE=$temporary/$1 CI_EVIDENCE_MODE=normal CI_EVIDENCE_FAULT=none
        CI_STATE=$ACACIA_CI_STATE
        mkdir -p "$CI_STATE"
        atomic "$CI_STATE/config.json" jq -n '{owner:"fixture",cluster:"fixture",namespace:"fixture",kubeconfig:"fixture",workers:1,worker_cpus:1,worker_memory_mib:1024,worker_disk_mib:1024}'
        fixture_input worker "${2:-container}"
        fixture_result worker
        directory=$CI_STATE/runs/worker
        printf '{}\n' >"$directory/submitted.json"
    }
    check() { "$@" >/dev/null || die "evidence assertion failed: $*"; }
    fixture manifest-order
    atomic "$directory/input/manifest.json" jq '.files |= reverse' "$directory/input/manifest.json"
    atomic "$directory/contract.json" jq -n --arg hash "$(digest "$directory/input/manifest.json")" '{input_sha256:$hash}'
    fixture_result worker
    ci collect worker >/dev/null
    check jq -e '.outcome=="passed"' "$directory/retained.json"
    fixture artifact-handoff
    mkdir "$temporary/products" "$temporary/control"
    printf 'built bundle input\n' >"$temporary/products/product"
    artifact=$(ci _artifacts "$temporary/products" "$directory/results/attempt/artifacts.tar" 65536 '["product"]')
    atomic "$directory/results/attempt/result.json" jq --argjson artifact "$artifact" '.artifacts=$artifact' "$directory/results/attempt/result.json"
    ci collect worker >/dev/null
    jq -n '{reference:("worker@sha256:"+("a"*64)),kde:{reference:("kde@sha256:"+("b"*64))}}' >"$CI_STATE/worker-image.json"
    captured=$(ci _capture --tier ui --artifacts-from worker)
    input=$CI_STATE/runs/$(jq -r .id <<<"$captured")/input
    check jq -e '.image == ("kde@sha256:"+("b"*64)) and .artifacts_from.run=="worker" and .command[-1]=="_ui-test"' <<<"$captured"
    check cmp "$CI_RECIPES/../../../containers/kde/session" "$input/bootstrap"
    check jq -e '.spec.template.spec.volumes | all(.hostPath.path // "" | startswith("/acacia-ci/caches/") | not)' <<<"$(ci _job "$(jq -r .id <<<"$captured")")"
    spec=$captured; output_control=$temporary/control
    extract_artifacts "$input" "$temporary/consumed"
    check cmp "$temporary/products/product" "$temporary/consumed/product"
    if ci _capture --tier ui --artifacts-from worker --snapshot-of foreign >"$temporary/error" 2>&1; then die 'foreign snapshot was accepted'; fi
    printf changed >>"$directory/results/attempt/artifacts.tar"
    extract_artifacts "$input" "$temporary/consumed-again"
    check cmp "$temporary/products/product" "$temporary/consumed-again/product"
    if ci _capture --tier ui --artifacts-from worker >"$temporary/error" 2>&1; then die 'changed producer archive was accepted'; fi
    check cmp "$temporary/products/product" "$temporary/consumed/product"
    atomic "$directory/retained.json" jq '.outcome="failed"' "$directory/retained.json"
    if ci _capture --tier ui --artifacts-from worker >"$temporary/error" 2>&1; then die 'failed producer was accepted'; fi
    tar -cf "$input/artifacts.tar" --transform 's,^product,../escape,' -C "$temporary/products" product
    spec=$(jq --arg hash "$(digest "$input/artifacts.tar")" '.artifacts_from.sha256=$hash' <<<"$captured")
    if (extract_artifacts "$input" "$temporary/unsafe") >"$temporary/error" 2>&1; then die 'artifact traversal was accepted'; fi
    fixture controller-in-progress
    mkdir "$directory/results/controller"
    mkfifo "$directory/results/controller/pending"
    state=$(ci _observe worker)
    check jq -e '.outcome=="passed"' <<<"$state"
    if ci collect worker >"$temporary/error" 2>&1; then die 'retention ignored incomplete controller evidence'; fi
    check test ! -f "$directory/retained.json"
    rm "$directory/results/controller/pending"
    ci collect worker >/dev/null
    check jq -e '.outcome=="passed"' "$directory/retained.json"
    for backend in container kubernetes; do
        for timing in before during; do
            fixture "$backend-$timing" "$backend"
            if [[ $timing == during ]]; then mv "$directory/results/attempt" "$CI_EVIDENCE_FIXTURE/published"; CI_EVIDENCE_MODE=during; fi
            ci collect worker >/dev/null
            check jq -e '.outcome=="passed" and (.attempts|length)==1 and .evidence_errors==[]' "$directory/retained.json"
        done
    done
    for mutation in run source image attempt contract malformed extra missing start incomplete duplicate metrics phases io pressure; do
        fixture "$mutation"
        path=$directory/results/attempt/result.json
        case $mutation in
            run) atomic "$path" jq '.run="foreign"' "$path" ;;
            source) atomic "$path" jq '.source.sha256=("f"*64)' "$path" ;;
            image) atomic "$path" jq '.image="foreign@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"' "$path" ;;
            attempt) atomic "$path" jq '.attempt="foreign"' "$path" ;;
            contract) atomic "$path" jq '.input_sha256=("f"*64)' "$path" ;;
            malformed) printf '{' >"$path" ;;
            extra) mkdir "$directory/results/extra"; printf '{' >"$directory/results/extra/result.json" ;;
            missing) rm "$path" ;;
            start) rm "$directory/results/attempt/started.json" ;;
            incomplete) atomic "$directory/execution.json" jq -n '{container_id:"container-fixture",attempts:["attempt","lost-attempt"],errors:[]}' ;;
            duplicate) cp -a "$directory/results/attempt" "$directory/results/extra" ;;
            metrics) atomic "$path" jq '.metrics=[]' "$path" ;;
            phases) atomic "$path" jq '.phases.workload_seconds=-1' "$path" ;;
            io) atomic "$path" jq '.io_accounting={rbytes:-1,wbytes:0,rios:0,wios:0}' "$path" ;;
            pressure) atomic "$path" jq '.pressure_accounting={cpu:{some_total_usec:"bad"},memory:null,io:null}' "$path" ;;
        esac
        ci collect worker >/dev/null
        check jq -e '.outcome=="infrastructure-failed" and (.evidence_errors|length)>0' "$directory/retained.json"
        ci cleanup worker >/dev/null
    done
    fixture non-null-accounting
    atomic "$directory/results/attempt/result.json" jq '
      .io_accounting={rbytes:1024,wbytes:2048,rios:4,wios:8} |
      .pressure_accounting={cpu:{some_total_usec:10,full_total_usec:0},memory:{some_total_usec:5,full_total_usec:2},io:null}
    ' "$directory/results/attempt/result.json"
    ci collect worker >/dev/null
    check jq -e '.outcome=="passed" and (.attempts|length)==1 and .evidence_errors==[]' "$directory/retained.json"
    ci cleanup worker >/dev/null
    for fault in find sha256sum stat; do
        fixture "collect-$fault"
        CI_EVIDENCE_FAULT=$fault
        if ci collect worker >"$temporary/error" 2>&1; then die "collection accepted $fault failure"; fi
        check test ! -f "$directory/retained.json"
        CI_EVIDENCE_FAULT=none
        ci collect worker >/dev/null
        CI_EVIDENCE_FAULT=$fault
        if ci cleanup worker >"$temporary/error" 2>&1; then die "cleanup accepted $fault failure"; fi
        check test ! -f "$directory/cleaned.json"
        check test "$(ci _available unrelated 1 1024)" = false
        CI_EVIDENCE_FAULT=none
        ci cleanup worker >/dev/null
    done
    for file in spec.json bootstrap recipes/mod.just; do
        fixture "input-${file//\//-}"
        if [[ $file == spec.json ]]; then atomic "$directory/input/$file" jq '.command=["false"]' "$directory/input/$file"
        else printf changed >>"$directory/input/$file"; fi
        ci collect worker >/dev/null
        check jq -e '.outcome=="infrastructure-failed" and (.evidence_errors|index("captured input contract is invalid"))!=null' "$directory/retained.json"
    done
    for backend in container kubernetes; do
        fixture "replacement-$backend" "$backend"
        ci collect worker >/dev/null
        CI_EVIDENCE_MODE=replaced
        if ci cleanup worker >"$temporary/error" 2>&1; then die 'cleanup removed a replacement execution object'; fi
        check test ! -f "$directory/cleaned.json"
    done
