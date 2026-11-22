# Options: --source commit|worktree, --revision REF, --root PATH, --image DIGEST,
# --backend kubernetes|container, --tier NAME, --only FILTER, --artifact PATH, --artifacts-from RUN,
# --cpus N, --memory-mib N, --disk-mib N, --output-mib N, --deadline SECONDS,
# --submission-deadline SECONDS, --iterations N, --cache-prefix PREFIX, --command ARGV...
# --cpus, --memory-mib and --disk-mib default to the worker size saved by up.
# Android adds a device sidecar to that size; admission charges the whole pod.
# Without --command, each tier runs in its own worker, every tier a Linux worker runs when
# none is given. The workers share one snapshot, and a step in several tiers runs only in
# the first one given. Prints each run's spec.
# Capture an immutable source snapshot and enqueue one verification workload per tier.
[group("runs")]
submit *args:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    options=(); tiers=(); command=()
    while (($#)); do
        case $1 in
            --tier) tiers+=("${2:?}"); shift 2 ;;
            --command) command=("$@"); break ;;
            *) options+=("$1"); shift ;;
        esac
    done
    if ((${#command[@]} || ${#tiers[@]} == 1)); then
        for tier in "${tiers[@]}"; do options+=(--tier "$tier"); done
        spec=$(ci _capture "${options[@]}" "${command[@]}")
        ci resume "$(jq -r .id <<<"$spec")" >/dev/null
        printf '%s\n' "$spec"
        exit 0
    fi
    ((${#tiers[@]})) || mapfile -t tiers < <(jq -r '.[]' <<<"$CI_DEFAULT_TIERS")
    name=$(identity); snapshot=; skipped=()
    for tier in "${tiers[@]}"; do
        spec=$(ci _capture "${options[@]}" --name "$name-$tier" --tier "$tier" "${skipped[@]}" ${snapshot:+--snapshot-of "$snapshot"})
        snapshot=${snapshot:-$(jq -r .id <<<"$spec")}
        ci resume "$(jq -r .id <<<"$spec")" >/dev/null
        printf '%s\n' "$spec"
        skipped+=(--skip-tier "$tier")
    done

[private]
_capture *args:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    root=$PWD; mode=commit; revision=HEAD; snapshot_of=; artifacts_from=
    spec=$(jq -c '{schema:1,backend:"kubernetes",cpus:.worker_cpus,memory_mib:.worker_memory_mib,disk_mib:.worker_disk_mib,output_mib:64,deadline:1800,iterations:1,
        cache_prefix:"acacia-ci",tiers:[],skip_tiers:[],only:[],artifacts:[],command:null}' <<<"$CI_CONFIG")
    image=
    name=$(identity)
    while (($#)); do
        case $1 in
            --root) root=${2:?}; shift 2 ;;
            --source) mode=${2:?}; shift 2 ;;
            --revision) revision=${2:?}; shift 2 ;;
            --image) image=${2:?}; shift 2 ;;
            --artifacts-from) artifacts_from=${2:?}; shift 2 ;;
            --name) name=${2:?}; shift 2 ;;
            # Another run of the same submission, whose snapshot this one shares.
            --snapshot-of) snapshot_of=${2:?}; shift 2 ;;
            --backend|--cache-prefix) key=${1#--}; key=${key//-/_}; spec=$(jq -c --arg key "$key" --arg value "${2:?}" '.[$key]=$value' <<<"$spec"); shift 2 ;;
            --cpus|--memory-mib|--disk-mib|--output-mib|--deadline|--submission-deadline|--iterations)
                positive "$1" "${2:?}"; key=${1#--}; key=${key//-/_}
                spec=$(jq -c --arg key "$key" --argjson value "$2" '.[$key]=$value' <<<"$spec"); shift 2 ;;
            --tier|--skip-tier|--only|--artifact)
                key=${1#--}; key=${key//-/_}; [[ $key != tier && $key != skip_tier ]] || key=${key}s; [[ $key != artifact ]] || key=artifacts
                [[ $key != artifacts ]] || relative_check "${2:?}"
                spec=$(jq -c --arg key "$key" --arg value "${2:?}" '.[$key] += [$value]' <<<"$spec"); shift 2 ;;
            --command) shift; (($#)) || die "--command requires an executable"; spec=$(jq -c --argjson command "$(jq -cn --args '$ARGS.positional' -- "$@")" '.command=$command' <<<"$spec"); break ;;
            *) die "unknown submit option: $1" ;;
        esac
    done
    if [[ -z $image ]]; then
        variant=reference
        if jq -e --argjson defaults "$CI_DEFAULT_TIERS" '.command == null and
            ((if .tiers == [] then $defaults else .tiers end) | index("ui") != null)' <<<"$spec" >/dev/null; then
            variant=kde.reference
        fi
        [[ -f $CI_STATE/worker-image.json ]] || die "publish worker images with just ci image first"
        image=$(jq -er ".$variant" "$CI_STATE/worker-image.json") || die "publish the $variant worker image with just ci image first"
    fi
    ui=false
    if jq -e '.tiers | index("ui") != null' <<<"$spec" >/dev/null; then
        jq -e '.tiers == ["ui"] and .command == null and .only == [] and .skip_tiers == []' <<<"$spec" >/dev/null || die "UI requires its own unfiltered artifact run"
        [[ -n $artifacts_from ]] || die "UI requires --artifacts-from a retained build run"
        ui=true
        spec=$(jq '.command=["bash","/input/recipes/worker-runtime","_ui-test"]' <<<"$spec")
    fi
    if jq -e '.tiers | index("android") != null' <<<"$spec" >/dev/null; then
        jq -e '.tiers == ["android"] and .backend == "kubernetes" and .command == null' <<<"$spec" >/dev/null || die "Android requires its own Kubernetes tier run"
        jq -e '.kvm == true' <<<"$CI_CONFIG" >/dev/null || die "Android needs KVM: after current runs finish, run just ci down then just ci up"
        device_image=$(jq -er '.android.reference' "$CI_STATE/worker-image.json") || die "publish the Android device image with just ci image first"
        image_check "$device_image"
        # Keep the saved worker size and charge the device to the same admission
        # budget. The pinned emulator raises the guest to 4 GiB; a 4 GiB device
        # was OOM-killed during boot, so leave another 2 GiB for its renderer.
        spec=$(jq --arg image "$device_image" '.android={image:$image,cpus:([1,([4,(.cpus/2|floor)]|min)]|max),memory_mib:6144} |
            .cpus += .android.cpus | .memory_mib += .android.memory_mib' <<<"$spec")
    fi
    if [[ -n $artifacts_from ]]; then
        [[ -z $snapshot_of || $snapshot_of == "$artifacts_from" ]] || die "artifacts and source must share a producer"
        snapshot_of=$artifacts_from
    fi
    image_check "$image"; name_check "$name"
    [[ $mode == commit || $mode == worktree ]] || die "source must be commit or worktree"
    jq -e --argjson config "$CI_CONFIG" '.backend == "kubernetes" or .backend == "container"' <<<"$spec" >/dev/null || die "unknown backend"
    jq -e --argjson cpus "$CI_CPUS" --argjson memory "$CI_MEMORY_MIB" '.cpus <= $cpus and .memory_mib <= $memory' <<<"$spec" >/dev/null || die "worker exceeds configured resources"
    jq -e '.output_mib <= .disk_mib' <<<"$spec" >/dev/null || die "output reservation exceeds the disk budget"
    mkdir -p "$CI_STATE/runs"
    directory=$CI_STATE/runs/$name
    mkdir "$directory"
    trap 'rm -rf -- "$directory"' EXIT
    mkdir "$directory/input" "$directory/results"
    if [[ -n $snapshot_of ]]; then
        name_check "$snapshot_of"
        shared=$CI_STATE/runs/$snapshot_of/input
        [[ -f $shared/source.tar && -f $shared/spec.json ]] || die "run $snapshot_of has no snapshot to share"
        # Workers mount their input read-only, so one copy serves every run.
        ln "$shared/source.tar" "$directory/input/source.tar"
        source=$(jq -c .source "$shared/spec.json")
    else
        source=$(ci _snapshot "$root" "$directory/input/source.tar" "$mode" "$revision")
    fi
    spec=$(jq --arg id "$name" --arg image "$image" --argjson source "$source" --argjson defaults "$CI_DEFAULT_TIERS" \
        '. + {id:$id, image:$image, source:$source} | if .tiers == [] then .tiers=$defaults else . end' <<<"$spec")
    source "$CI_RECIPES/inputs.sh"
    if [[ -n $artifacts_from ]]; then
        handoff=$(freeze_artifacts "$artifacts_from" "$directory/input")
        jq -e --argjson source "$source" '.source == $source' <<<"$handoff" >/dev/null || die "artifact source differs from snapshot"
        spec=$(jq --argjson handoff "$handoff" '.artifacts_from=$handoff' <<<"$spec")
    fi
    cp -a "$CI_RECIPES" "$directory/input/recipes"
    # Export the canonical Bash bodies, so runtime images need no build runner.
    just --justfile "$CI_RECIPES/mod.just" --dump --dump-format json >"$directory/recipes.json"
    mkdir "$directory/input/recipes/runtime"
    for recipe in _worker _worker-attempt _capture-output _artifacts _ui-test _android-wait; do
        jq -er --arg name "$recipe" '.recipes[$name] | select(.shebang) | .body | map(join("")) | join("\n")' \
            "$directory/recipes.json" >"$directory/input/recipes/runtime/$recipe"
    done
    rm "$directory/recipes.json"
    bootstrap=containers/fedora/worker
    if $ui; then bootstrap=containers/kde/session; fi
    cp "$CI_RECIPES/../../../$bootstrap" "$directory/input/bootstrap"
    printf '%s\n' "$spec" | atomic "$directory/input/spec.json"
    source "$CI_RECIPES/inputs.sh"
    seal_input "$directory/input"
    trap - EXIT
    printf '%s\n' "$spec"

[private]
_snapshot root destination mode="commit" revision="HEAD":
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    root=$(realpath "$1"); destination=$(realpath -m "$2"); mode=$3; revision=$4
    base=$(git -C "$root" rev-parse --verify "$revision^{commit}")
    mkdir -p "${destination%/*}"
    temporary=$(mktemp -d "${destination%/*}/snapshot.XXXXXX")
    trap 'rm -rf -- "$temporary"' EXIT
    # Reject gitlinks by Git metadata, including uninitialized submodules
    # whose missing worktree directories would otherwise be skipped.
    git -C "$root" ls-tree -rz --full-tree "$base" >"$temporary/tree"
    while IFS= read -r -d '' entry; do
        [[ $entry != 160000\ * ]] || die "submodules are not supported in source snapshots"
    done <"$temporary/tree"
    if [[ $mode == worktree ]]; then
        git -C "$root" ls-files --stage -z >"$temporary/index"
        while IFS= read -r -d '' entry; do
            [[ $entry != 160000\ * ]] || die "submodules are not supported in source snapshots"
        done <"$temporary/index"
    fi
    checkout=$temporary/source
    git init --quiet --template= "$checkout"
    git -C "$checkout" -c protocol.file.allow=always fetch --quiet --depth=1 "$root" "$base"
    git -C "$checkout" checkout --quiet --detach FETCH_HEAD
    case $mode in
        worktree)
            [[ $base == "$(git -C "$root" rev-parse HEAD)" ]] || die "worktree snapshots must use current HEAD"
            find "$checkout" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf -- {} +
            git -C "$root" ls-files -z --cached >"$temporary/names"
            sort -zu "$temporary/names" >"$temporary/sorted"
            while IFS= read -r -d '' name; do
                relative_check "$name"
                [[ -e $root/$name || -L $root/$name ]] || continue
                inside "$root" "$root/$name"
                [[ -f $root/$name || -L $root/$name ]] || die "unsupported snapshot file: $name"
                mkdir -p -- "$(dirname "$checkout/$name")"
                cp -a -- "$root/$name" "$checkout/$name"
            done <"$temporary/sorted"
            ;;
        commit) ;;
        *) die "unknown source mode: $mode" ;;
    esac
    while IFS= read -r -d '' path; do inside "$checkout" "$path"; done < <(find "$checkout" -type l -print0)
    rm -f "$checkout/.git/FETCH_HEAD"
    tar -cf "$destination" -C "$temporary" source
    jq -n --arg mode "$mode" --arg revision "$base" --arg sha256 "$(digest "$destination")" '{mode:$mode, revision:$revision, sha256:$sha256}'

[private]
_repeat previous backend prefix iterations:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    [[ -f $CI_RUN/input/recipes/mod.just ]] || die "this run predates the Just worker; submit a new snapshot before benchmarking"
    if jq -e '.android != null' <<<"$CI_SPEC" >/dev/null; then
        [[ $2 == kubernetes ]] || die "Android requires its own Kubernetes tier run"
    fi
    name=$(identity)
    directory=$CI_STATE/runs/$name
    mkdir "$directory"
    cp -a "$CI_RUN/input" "$directory/input"
    mkdir "$directory/results"
    jq --arg id "$name" --arg parent "$1" --arg backend "$2" --arg prefix "$3" --argjson iterations "$4" \
        '.id=$id | .parent_run=$parent | .backend=$backend | .cache_prefix=$prefix | .iterations=$iterations' <<<"$CI_SPEC" | atomic "$directory/input/spec.json"
    source "$CI_RECIPES/inputs.sh"
    seal_input "$directory/input"
    cat "$directory/input/spec.json"
