# Options: --workers N, --cpus N, --memory-mib N and --disk-mib N size the workers: how many
# run side by side, and the CPUs, memory and disk each one gets. They start at 4 workers of
# 8 CPUs, 8192 MiB and 16384 MiB of disk, are saved, and any later up changes them.
# --gpu-shares N allows N workers to share the render nodes (default 8).
# Existing nodes without /dev/dri or /dev/kvm require down then up after current runs finish.
# --cluster NAME, --registry-port PORT and --node-image DIGEST are fixed at the first up.
# ACACIA_KIND selects the Kind executable.
# Docker without user-namespace mapping, such as rootful docker or Docker Desktop's
# WSL integration, leaves the results workers write owned by root and readable
# only by root, so the CI runs as root there.

# Start the dedicated Kind cluster, registry and Kvrocks cache, sized for the saved workers.
[group("infrastructure")]
up *args:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    mkdir -p "$CI_STATE"
    exec 9>"$CI_STATE/.infrastructure.lock"
    flock 9
    settings=$(ci _settings "$@")
    if [[ ! -f $CI_STATE/config.json ]]; then
        binary=${ACACIA_KIND:-$(type -P kind || true)}
        [[ -x $binary ]] || die "kind is not installed; set ACACIA_KIND to its executable"
        settings=$(jq --arg owner "$(tr -d - </proc/sys/kernel/random/uuid)" --arg state "$CI_STATE" --arg kind "$(realpath "$binary")" \
            '. + {owner:$owner, state:$state, kind:$kind, kubeconfig:($state + "/kubeconfig")}' <<<"$settings")
    fi
    render_nodes=()
    for path in /dev/dri/renderD*; do [[ ! -c $path ]] || render_nodes+=("$path"); done
    udmabuf=false
    [[ ! -c /dev/udmabuf ]] || udmabuf=true
    settings=$(jq --argjson udmabuf "$udmabuf" '.gpu_udmabuf=$udmabuf' <<<"$settings")
    settings=$(jq --argjson nodes "$(jq -cn --args '$ARGS.positional' -- "${render_nodes[@]}")" '.gpu_render_nodes=$nodes' <<<"$settings")
    kvm=false
    [[ ! -c /dev/kvm ]] || kvm=true
    settings=$(jq --argjson kvm "$kvm" '.kvm=$kvm' <<<"$settings")
    # Check the existing node before publishing settings the coordinator will read.
    if [[ -f $CI_STATE/config.json ]]; then
        config
        if node_owned; then
            if ((${#render_nodes[@]})); then
                engine container inspect "$CI_CLUSTER-control-plane" | jq -e '.[0].Mounts | any(.Source == "/dev/dri" and .Destination == "/dev/dri")' >/dev/null ||
                    die "GPU passthrough needs a recreated node: after current runs finish, run just ci down then just ci up"
            fi
            if $kvm; then
                engine container inspect "$CI_CLUSTER-control-plane" | jq -e '.[0].Mounts | any(.Source == "/dev/kvm" and .Destination == "/dev/kvm")' >/dev/null ||
                    die "Android emulation needs a recreated node: after current runs finish, run just ci down then just ci up"
            fi
            if $udmabuf; then
                engine container inspect "$CI_CLUSTER-control-plane" | jq -e '.[0].Mounts | any(.Source == "/dev/udmabuf" and .Destination == "/dev/udmabuf")' >/dev/null ||
                    die "KDE software rendering needs a recreated node: after current runs finish, run just ci down then just ci up"
            fi
        fi
    fi
    printf '%s\n' "$settings" | atomic "$CI_STATE/config.json"
    config
    for name in $(jq -r 'keys[]' <<<"$CI_DOWNLOAD_CACHES"); do mkdir -p "$CI_STATE/caches/$name"; done
    if ! node_owned; then
        ci _kind-config | atomic "$CI_STATE/kind.json"
        kind create cluster --name "$CI_CLUSTER" --config "$CI_STATE/kind.json" --kubeconfig "$(jq -r .kubeconfig <<<"$CI_CONFIG")" --wait 180s >&2
    fi
    # Docker changes a memory limit only with its swap limit; twice the memory is either engine's default for a new container.
    memory=$((CI_MEMORY_MIB+2048))
    # The engines refuse a CPU limit above the host's count, which workers filling the host would ask for.
    cpus=$((CI_CPUS+2)); (( cpus <= $(nproc) )) || cpus=$(nproc)
    # Podman gives the node 2048 pids, which count threads, and every worker shares them: two 8-CPU
    # builds exhaust them and rustc and git fail to start threads. CPUs, memory and the deadline
    # bound each worker instead, as containers/fedora/run bounds the dev container.
    engine update --cpus "$cpus" --memory "${memory}m" --memory-swap "$((2*memory))m" --pids-limit -1 "$CI_CLUSTER-control-plane" >&2
    ci _gpu-setup
    ci _kvm-setup
    port=$(jq -r .registry_port <<<"$CI_CONFIG")
    ci _service registry docker.io/library/registry@sha256:21078ecfcba8a0cd7e1a384f75b3509899661dd21823bf1da21b5a4674aaceb9 "$CI_STATE/registry:/var/lib/registry" --publish "127.0.0.1:$port:5000" -- >/dev/null
    # Kvrocks keeps the compiled crates on disk, so the cache outgrows memory. The block cache fits the
    # service's 1 GiB, blob files spare large values from compaction, compaction reaches every file once
    # a TTL so expired crates leave the disk, and no WAL is archived because nothing replicates it.
    cache=$(ci _service cache docker.io/apache/kvrocks@sha256:d389bf9a7911d243e69b240ee9697cdb83f31ef696a6d1e13fb4aeb6152818df "$CI_STATE/cache:/data" --user 0 --entrypoint kvrocks -- \
        -c /var/lib/kvrocks/kvrocks.conf --dir /data --bind 0.0.0.0 --rocksdb.block_cache_size 256 --rocksdb.enable_blob_files yes \
        --rocksdb.periodic_compaction_seconds "$CI_CACHE_TTL" --rocksdb.wal_ttl_seconds 0 --rocksdb.wal_size_limit_mb 0)
    ip=$(jq -r '.[0].NetworkSettings.Networks.kind.IPAddress' <<<"$cache")
    CI_CONFIG=$(jq --arg cache "redis://$ip:6666" --arg container "redis://$CI_CLUSTER-cache:6666" '.cache_endpoint=$cache | .container_cache_endpoint=$container' <<<"$CI_CONFIG")
    path=/etc/containerd/certs.d/localhost:$port
    engine exec "$CI_CLUSTER-control-plane" mkdir -p "$path"
    printf '[host."http://%s-registry:5000"]\n  capabilities = ["pull", "resolve"]\n' "$CI_CLUSTER" | engine exec -i "$CI_CLUSTER-control-plane" cp /dev/stdin "$path/hosts.toml"
    jq -n --arg name "$CI_NAMESPACE" --arg owner "$CI_OWNER" '{apiVersion:"v1",kind:"Namespace",metadata:{name:$name,labels:{"acacia.ci.owner":$owner}}}' | kube apply -f - >&2
    jq -n --arg namespace "$CI_NAMESPACE" --arg cpus "$CI_CPUS" --arg memory "${CI_MEMORY_MIB}Mi" --arg pods "$CI_WORKERS" \
        '{apiVersion:"v1",kind:"ResourceQuota",metadata:{name:"workers",namespace:$namespace},spec:{hard:{"requests.cpu":$cpus,"limits.cpu":$cpus,"requests.memory":$memory,"limits.memory":$memory,pods:$pods}}}' | kube apply -f - >&2
    for attempt in {1..30}; do
        engine exec "$CI_CLUSTER-cache" redis-cli -p 6666 ping >&2 && break
        ((attempt < 30)) || die "the cache never answered"
        sleep 1
    done
    curl --fail --silent --retry 30 --retry-connrefused --retry-delay 1 --max-time 2 "http://localhost:$port/v2/" >/dev/null
    printf '%s\n' "$CI_CONFIG" | atomic "$CI_STATE/config.json"
    exec 8>"$CI_STATE/.admission.lock"
    flock 8
    rm -f "$CI_STATE/draining.json"
    flock -u 8
    flock -u 9
    ci _start
    printf '%s\n' "$CI_CONFIG"

# Print the saved settings with the options applied, or the defaults before the first up.
[private]
_settings *args:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    initialized=false
    settings='{"schema":1,"cluster":"acacia-ci","namespace":"acacia-ci","registry_port":5055,"node_image":"docker.io/kindest/node@sha256:1aac8018c42eb5d48fae5be507caaee789fc6d9b9b3f560359dd4157ac00d4f6","workers":4,"worker_cpus":8,"worker_memory_mib":8192,"worker_disk_mib":16384,"gpu_shares":8}'
    if [[ -f $CI_STATE/config.json ]]; then settings=$(jq '.gpu_shares //= 8' "$CI_STATE/config.json"); initialized=true; fi
    while (($#)); do
        case $1 in
            --cluster|--node-image)
                ! $initialized || die "$1 is fixed once the CI is up"
                key=${1#--}; key=${key//-/_}; settings=$(jq -c --arg key "$key" --arg value "${2:?}" '.[$key]=$value' <<<"$settings"); shift 2 ;;
            --registry-port|--workers|--cpus|--memory-mib|--disk-mib|--gpu-shares)
                [[ $1 != --registry-port ]] || ! $initialized || die "$1 is fixed once the CI is up"
                positive "$1" "${2:?}"; key=${1#--}; key=${key//-/_}
                [[ $key == registry_port || $key == workers || $key == gpu_shares ]] || key=worker_$key
                settings=$(jq -c --arg key "$key" --argjson value "$2" '.[$key]=$value' <<<"$settings"); shift 2 ;;
            *) die "unknown up option: $1" ;;
        esac
    done
    name_check "$(jq -r .cluster <<<"$settings")"
    image_check "$(jq -r .node_image <<<"$settings")"
    jq -e '.worker_memory_mib >= 512 and .registry_port >= 1024 and .registry_port <= 65535' <<<"$settings" >/dev/null || die "invalid worker memory or registry port"
    printf '%s\n' "$settings"

[private]
_service suffix image mount +args:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    suffix=$1; image=$2; mount=$3; shift 3
    name=$CI_CLUSTER-$suffix
    extra=()
    while [[ $1 != -- ]]; do extra+=("$1"); shift; done
    shift
    # A service whose image or arguments changed is created again; its data lives in the mount.
    spec=$(printf '%s\0' "$image" "$mount" "${extra[@]}" -- "$@" | sha256sum | cut -c1-64)
    observation=$(ci _container-observe "$name" "$CI_STATE/$suffix-read.json")
    [[ $(jq -r .state <<<"$observation") != unknown ]] || die "service runtime state is unknown"
    if [[ $(jq -r .state <<<"$observation") == present ]]; then
        owned "$(jq -r '.container.Config.Labels["acacia.ci.owner"]' <<<"$observation")"
        if [[ $(jq -r '.container.Config.Labels["acacia.ci.service"] // ""' <<<"$observation") == "$spec" ]]; then
            engine start "$name" >&2
            engine container inspect "$name"
            exit 0
        fi
        engine rm --force "$name" >&2
    fi
    mkdir -p "${mount%%:*}"
    engine run -d --name "$name" --network kind --restart unless-stopped --label "acacia.ci.owner=$CI_OWNER" --label "acacia.ci.service=$spec" \
        --security-opt label=disable --cpus 1 --memory 1g --volume "$mount" "${extra[@]}" "$image" "$@" >&2
    engine container inspect "$name"

# Publish the worker, bundle-only KDE and Android device images by digest.
[group("infrastructure")]
image local-image:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    exec 9>"$CI_STATE/.infrastructure.lock"
    flock 9
    port=$(jq -r .registry_port <<<"$CI_CONFIG")
    repository=localhost:$port/acacia-worker
    # Podman needs explicit HTTP registry configuration; Docker trusts localhost.
    printf '[[registry]]\nlocation = "localhost:%s"\ninsecure = true\n' "$port" >"$CI_STATE/registries.conf"
    export CONTAINERS_REGISTRIES_CONF=$CI_STATE/registries.conf
    base=$(ci _publish-image "$1" "$repository")
    # The device and runtime images contain no worker toolchains. Their builds
    # can outlast the short host-operation deadline.
    iid=$(mktemp "$CI_STATE/kde-image.XXXXXX")
    trap 'rm -f "$iid"' EXIT
    ACACIA_CI_HOST_TIMEOUT=1800 engine build --iidfile "$iid" \
        --file "$CI_RECIPES/../../../containers/kde/Containerfile" "$CI_RECIPES/../../.." >&2
    kde=$(ci _publish-image "$(cat "$iid")" "$repository")
    ACACIA_CI_HOST_TIMEOUT=1800 engine build --iidfile "$iid" \
        --file "$CI_RECIPES/../../../containers/android/Containerfile" "$CI_RECIPES/../../.." >&2
    android=$(ci _publish-image "$(cat "$iid")" "$repository")
    atomic "$CI_STATE/worker-image.json" jq -n --argjson base "$base" --argjson kde "$kde" --argjson android "$android" '$base + {kde:$kde,android:$android}'
    ci _prune-images
    cat "$CI_STATE/worker-image.json"

[private]
_publish-image local-image repository:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    info=$(engine image inspect "$1")
    jq -e '.[0] | .Os == "linux" and .Architecture == "amd64"' <<<"$info" >/dev/null || die "worker must be Linux amd64"
    image_id=$(jq -r '.[0].Id | sub("^sha256:"; "")' <<<"$info")
    repository=$2
    engine tag "$image_id" "$repository:$image_id"
    ACACIA_CI_HOST_TIMEOUT=1800 engine push "$repository:$image_id" >&2
    digest=$(curl -fsSI --max-time 30 -H "Accept: $CI_MANIFEST_TYPES" "http://localhost:$(jq -r .registry_port <<<"$CI_CONFIG")/v2/acacia-worker/manifests/$image_id" | tr -d '\r' | sed -n 's/^docker-content-digest:[[:space:]]*//Ip')
    reference=$repository@$digest
    image_check "$reference"
    ACACIA_CI_HOST_TIMEOUT=1800 engine pull "$reference" >&2
    actual=$(engine image inspect "$reference" | jq -r '.[0].Id | sub("^sha256:"; "")')
    [[ $actual == "$image_id" ]] || die "published image differs from selected image"
    jq -n --arg id "sha256:$image_id" --arg reference "$reference" '{image_id:$id,reference:$reference}'

# Runs name their image by digest, and a queued run pulls it only at launch, so the
# registry keeps every image an unfinished run names. The registry's garbage collection
# runs under the infrastructure lock that image holds, so no push races it.
[private]
_prune-images:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    port=$(jq -r .registry_port <<<"$CI_CONFIG")
    repository=localhost:$port/acacia-worker
    registry=http://localhost:$port/v2/acacia-worker
    unfinished=()
    for spec in "$CI_STATE"/runs/*/input/spec.json; do
        [[ -f ${spec%/input/spec.json}/cleaned.json ]] || unfinished+=("$spec")
    done
    keep=$(jq -n -c --slurpfile current "$CI_STATE/worker-image.json" '[$current[0].reference, $current[0].kde.reference, $current[0].android.reference] + [inputs | .image, .android.image // empty]' "${unfinished[@]}" </dev/null)
    # image tags each published image with its image ID.
    tags=$(curl -fsS --max-time 30 "$registry/tags/list" | jq -r '.tags // [] | .[]')
    kept_ids=
    for tag in $tags; do
        digest=$(curl -fsSI --max-time 30 -H "Accept: $CI_MANIFEST_TYPES" "$registry/manifests/$tag" | tr -d '\r' | sed -n 's/^docker-content-digest:[[:space:]]*//Ip')
        if jq -e --arg reference "$repository@$digest" 'index($reference)' <<<"$keep" >/dev/null; then kept_ids+=$tag$'\n'; continue; fi
        curl -fsS -X DELETE --max-time 30 "$registry/manifests/$digest" >/dev/null
    done
    if ! collected=$(engine exec "$CI_CLUSTER-registry" registry garbage-collect --delete-untagged /etc/distribution/config.yml 2>&1); then
        printf '%s\n' "$collected" >&2
        die "registry garbage collection failed"
    fi
    # The host holds what image tagged and pulled under the registry's name. Only those
    # names go, so an image that also carries another name keeps it. Docker deletes an
    # image with its last tag. Podman keeps it under its digest, which it cannot untag,
    # so an image left with no name but a registry digest goes by its ID.
    ids=$(engine image ls --quiet --no-trunc --filter "reference=$repository" | sort -u)
    for id in $ids; do
        grep -qxF "${id#sha256:}" <<<"$kept_ids" && continue
        containers=$(engine container ls --all --filter "ancestor=$id" --quiet)
        [[ -z $containers ]] || continue
        names=$(engine image inspect --format '{{{{range .RepoTags}}{{{{println .}}{{{{end}}{{{{range .RepoDigests}}{{{{println .}}{{{{end}}' "$id")
        other=false
        for name in $names; do
            case $name in
            "$repository":*) engine rmi "$name" >&2 ;;
            "$repository"@*) ;;
            *) other=true ;;
            esac
        done
        if ! $other && engine image inspect "$id" >/dev/null 2>&1; then engine rmi "$id" >&2; fi
    done
    if node_owned; then
        unused=$(engine exec "$CI_CLUSTER-control-plane" crictl images --output json | jq -r --arg repository "$repository@" --argjson keep "$keep" \
            '.images[] | select(any(.repoDigests[]; startswith($repository)) and all(.repoDigests[]; . as $digest | $keep | index($digest) == null)) | .id')
        for id in $unused; do engine exec "$CI_CLUSTER-control-plane" crictl rmi "$id" >&2; done
    fi

# Print shared-cache settings for containers/fedora/run.
[group("infrastructure")]
cache-env:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    printf 'export SCCACHE_REDIS_ENDPOINT=%q\nexport SCCACHE_REDIS_KEY_PREFIX=acacia-ci\nexport SCCACHE_REDIS_EXPIRATION=%s\nexport ACACIA_CACHE_NETWORK=kind\n' \
        "$(jq -r .container_cache_endpoint <<<"$CI_CONFIG")" "$CI_CACHE_TTL"

# Remove idle cluster nodes after retaining results. Registry/cache data survives.
[group("infrastructure")]
down:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    exec 9>"$CI_STATE/.infrastructure.lock" 8>"$CI_STATE/.admission.lock"
    flock 9; flock 8
    atomic "$CI_STATE/draining.json" jq -n --argjson at "$(now)" '{started_at:$at}'
    touch "$CI_STATE/.coordinator-stop"
    flock -u 8
    for spec in "$CI_STATE"/runs/*/input/spec.json; do
        [[ ! -f ${spec%/input/spec.json}/cleaned.json ]] || continue
        name=$(jq -r .id "$spec")
        ci status "$name" | jq -e '.terminal == true' >/dev/null || die "finish or cancel queued and active runs first"
        if [[ ! -f ${spec%/input/spec.json}/cleaned.json ]]; then ci collect "$name" >/dev/null; ci cleanup "$name" >/dev/null; fi
    done
    for stage in "$CI_STATE"/stages/*/stage.json; do
        jq -e '.phase == "cleaned"' "$stage" >/dev/null || die "finish or cancel staging first"
    done
    if node_owned; then
        kube get pods -n "$CI_NAMESPACE" -o json | jq -e 'all(.items[]; .status.phase == "Succeeded" or .status.phase == "Failed")' >/dev/null || die "cluster still has active workers"
        touch "$CI_STATE/.coordinator-stop"
        kind delete cluster --name "$CI_CLUSTER" --kubeconfig "$(jq -r .kubeconfig <<<"$CI_CONFIG")" >&2
    fi
