[private]
_test-source-layouts:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    export GIT_AUTHOR_NAME=fixture GIT_AUTHOR_EMAIL=fixture@example.invalid GIT_COMMITTER_NAME=fixture GIT_COMMITTER_EMAIL=fixture@example.invalid
    for repository in root dependency; do
        git init --quiet --template= "$temporary/$repository"
        printf source >"$temporary/$repository/file"
        git -C "$temporary/$repository" add file
        git -C "$temporary/$repository" -c core.hooksPath=/dev/null commit --quiet -m fixture
    done
    ci _snapshot "$temporary/root" "$temporary/plain.tar" >/dev/null
    ordinary=$(git -C "$temporary/root" rev-parse HEAD)
    git -C "$temporary/root" -c protocol.file.allow=always submodule add --quiet "$temporary/dependency" nested/dependency
    if ci _snapshot "$temporary/root" "$temporary/staged.tar" worktree >"$temporary/error" 2>&1; then die 'staged gitlink was omitted'; fi
    git -C "$temporary/root" -c core.hooksPath=/dev/null commit --quiet -am submodule
    for state in initialized uninitialized; do
        [[ $state != uninitialized ]] || git -C "$temporary/root" submodule deinit --force --all >/dev/null
        for mode in commit worktree; do
            if ci _snapshot "$temporary/root" "$temporary/$state-$mode.tar" "$mode" >"$temporary/error" 2>&1; then die "submodule snapshot accepted: $state $mode"; fi
            [[ ! -f $temporary/$state-$mode.tar ]] || die 'incomplete source archive was published'
        done
    done
    ci _snapshot "$temporary/root" "$temporary/historical.tar" commit "$ordinary" >/dev/null
    [[ $(tar -xOf "$temporary/historical.tar" source/file) == source ]]

[private]
_test-worker-images:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    source "$CI_RECIPES/fixture.sh"
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    export ACACIA_CI_STATE=$temporary/state CI_IMAGE_FIXTURE=$temporary
    CI_STATE=$ACACIA_CI_STATE
    mkdir -p "$temporary/bin" "$CI_STATE/runs/queued/input" "$CI_STATE/runs/cleaned/input"
    jq -n '{owner:"fixture",cluster:"fixture",registry_port:15066,workers:1,worker_cpus:8,worker_memory_mib:4096}' >"$CI_STATE/config.json"
    jq -n '{image:("localhost:15066/acacia-worker@sha256:"+("4"*64)),android:{image:("localhost:15066/acacia-worker@sha256:"+("6"*64))}}' >"$CI_STATE/runs/queued/input/spec.json"
    jq -n '{image:("localhost:15066/acacia-worker@sha256:"+("3"*64))}' >"$CI_STATE/runs/cleaned/input/spec.json"
    touch "$CI_STATE/runs/cleaned/cleaned.json"
    cat >"$temporary/bin/engine-stub" <<'SH'
    #!/usr/bin/env bash
    set -euo pipefail
    case "$1 $2" in
        'image inspect')
            if [[ $3 == base-local || $3 == *sha256:1* ]]; then id=a
            elif [[ $3 == *sha256:b* || $3 == *sha256:2* ]]; then id=b
            elif [[ $3 == *sha256:e* || $3 == *sha256:5* ]]; then id=e
            else exit 1; fi
            jq -n --arg id "$(printf "$id%.0s" {1..64})" '[{Os:"linux",Architecture:"amd64",Id:("sha256:"+$id)}]' ;;
        'build --iidfile')
            [[ $4 == --file ]]
            case $5 in
                */containers/kde/Containerfile) id=b; variant=kde ;;
                */containers/android/Containerfile) id=e; variant=android ;;
                *) exit 1 ;;
            esac
            [[ ${CI_IMAGE_FIXTURE_FAIL:-} != "$variant" ]] || exit 1
            printf 'sha256:%s\n' "$(printf "$id%.0s" {1..64})" >"$3" ;;
        'tag '*|'push '*|'pull '*) printf '%s\n' "$*" >>"$CI_IMAGE_FIXTURE/engine-calls" ;;
        'image ls') printf 'sha256:%s\n' "$(printf 'c%.0s' {1..64})" ;;
        'container ls') [[ " $* " != *"ancestor=sha256:c"* ]] || printf 'in-use\n' ;;
        'exec fixture-registry') ;;
        *) printf 'unexpected engine call: %s\n' "$*" >&2; exit 1 ;;
    esac
    SH
    engine_stub "$temporary/bin/engine-stub"
    cat >"$temporary/bin/curl" <<'SH'
    #!/usr/bin/env bash
    set -euo pipefail
    url=${*: -1}
    case $url in
        */tags/list) jq -n '["a","b","c","d","e","f"] | {tags:map(. * 64)}' ;;
        */manifests/*)
            tag=${url##*/}
            if [[ " $* " == *' DELETE '* ]]; then
                printf '%s\n' "$tag" >>"$CI_IMAGE_FIXTURE/deleted"
            else
                declare -A digits=([a]=1 [b]=2 [c]=3 [d]=4 [e]=5 [f]=6)
                digit=${digits[${tag:0:1}]:?}
                printf 'Docker-Content-Digest: sha256:%s\r\n' "$(printf "$digit%.0s" {1..64})"
            fi ;;
        *) exit 1 ;;
    esac
    SH
    chmod +x "$temporary/bin/curl"
    export PATH="$temporary/bin:$PATH"
    ci image base-local >"$temporary/published.json"
    jq -e '.reference == ("localhost:15066/acacia-worker@sha256:"+("1"*64)) and
        .image_id == ("sha256:"+("a"*64)) and
        .kde.reference == ("localhost:15066/acacia-worker@sha256:"+("2"*64)) and
        .kde.image_id == ("sha256:"+("b"*64)) and
        .android.reference == ("localhost:15066/acacia-worker@sha256:"+("5"*64)) and
        .android.image_id == ("sha256:"+("e"*64))' "$temporary/published.json" >/dev/null
    [[ $(cat "$temporary/deleted") == "sha256:$(printf '3%.0s' {1..64})" ]] || die 'pruning removed a current or queued image'
    [[ $(grep -c '^push ' "$temporary/engine-calls") == 3 ]] || die 'all images must be pushed'
    [[ $(grep -c '^pull ' "$temporary/engine-calls") == 3 ]] || die 'all published digests must be verified'
    for variant in kde android; do
        if CI_IMAGE_FIXTURE_FAIL=$variant ci image base-local >"$temporary/failed.log" 2>&1; then die 'failed layer build succeeded'; fi
        cmp "$temporary/published.json" "$CI_STATE/worker-image.json" || die 'failed build changed the published images'
    done
