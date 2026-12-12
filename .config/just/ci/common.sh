#!/usr/bin/env bash
# Shared shell primitives only; the Just recipes own the execution lifecycle.
set -euo pipefail
shopt -s nullglob
CI_RECIPES=${ACACIA_CI_RECIPES:?}
export ACACIA_CI_STATE
ACACIA_CI_STATE=$(realpath -m "${ACACIA_CI_STATE:-${XDG_STATE_HOME:-$HOME/.local/state}/acacia-ci}")
CI_STATE=$ACACIA_CI_STATE
# Every tier a Linux x86_64 worker can run, in the order a submission
# without --tier gives them their own workers. The net tier is not one: its
# steps drive a container engine, which workers do not have. The ui tier
# consumes retained bundles in the separate KDE runtime through ci ui.
CI_DEFAULT_TIERS='["any","any-dev-only-host","host","dev-only-host","linux","web","no-std"]'
# Seconds a compiled crate stays in the shared cache after sccache writes it.
CI_CACHE_TTL=86400
CI_BENCH_STATUS_SCHEMA=0
CI_GPU_RESOURCE=acacia.ci/gpu
CI_DEVICE_PLUGIN_IMAGE=docker.io/squat/generic-device-plugin@sha256:8dc84958301f054bf72d9753a7a2c9af3d6642a9844b34d1171b3f2cdb4a15f6
# What builds download, kept between runs under $CI_STATE/caches and mounted where each worker
# looks for it, as containers/fedora/run does. Nothing compiled is kept, so every run builds clean.
CI_DOWNLOAD_CACHES='{"cargo-registry":"/root/.cargo/registry","cargo-git":"/root/.cargo/git","nuget":"/root/.nuget/packages"}'
# The manifest types a registry may answer with, so it reports the digest an engine pulls.
CI_MANIFEST_TYPES=application/vnd.oci.image.index.v1+json,application/vnd.oci.image.manifest.v1+json,application/vnd.docker.distribution.manifest.list.v2+json,application/vnd.docker.distribution.manifest.v2+json

die() { printf 'acacia-ci: %s\n' "$*" >&2; exit 1; }
ci() { just --quiet --tempdir /tmp --justfile "$CI_RECIPES/mod.just" "$@" 4>&- 5>&- 6>&- 7>&- 8>&- 9>&-; }
now() { date +%s.%N; }
identity() { printf '%s-%s-%s\n' "${1:-ci}" "$(date -u +%Y%m%d-%H%M%S)" "$(tr -d - </proc/sys/kernel/random/uuid | cut -c1-12)"; }
digest() {
    local value
    value=$(sha256sum -- "$1") || return 1
    value=${value#\\}; value=${value:0:64}
    [[ $value =~ ^[a-f0-9]{64}$ ]] || return 1
    printf '%s\n' "$value"
}
name_check() { [[ $1 =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]] || die "invalid resource name: $1"; }
image_check() { [[ $1 =~ ^[^[:space:]@]+@sha256:[a-f0-9]{64}$ ]] || die "image must be pinned by registry digest"; }
positive() { [[ $2 =~ ^[1-9][0-9]*$ ]] || die "$1 must be a positive integer"; }
relative_check() {
    [[ -n $1 && $1 != /* && $1 != . && /$1/ != */../* && /$1/ != */.git/* ]] || die "expected a relative non-Git path: $1"
}
inside() { [[ $(realpath -m -- "$2") == "$1"/* ]] || die "path escapes workspace: $2"; }
# Supplying the producer as arguments also checks its exit status before
# publication. A pipe consumer cannot discover whether its producer failed.
atomic() (
    local destination=$1 temporary raw
    shift
    mkdir -p -- "${destination%/*}" || exit 1
    temporary=$(mktemp "${destination}.XXXXXX") || exit 1
    raw=$temporary.input
    trap 'rm -f -- "$temporary" "$raw"' EXIT
    if (($#)); then "$@" >"$raw" || exit 1; else cat >"$raw" || exit 1; fi
    jq -S -s 'if length == 1 then .[0] else error("expected exactly one JSON document") end' "$raw" >"$temporary" || exit 1
    # Flush the new file and its rename, not other workers' filesystem writes.
    sync "$temporary" || exit 1
    mv -f -- "$temporary" "$destination" || exit 1
    sync "${destination%/*}" || exit 1
)
config() {
    [[ -f $CI_STATE/config.json ]] || die "initialize CI first with just ci up"
    CI_CONFIG=$(cat "$CI_STATE/config.json")
    CI_OWNER=$(jq -r .owner <<<"$CI_CONFIG")
    CI_CLUSTER=$(jq -r .cluster <<<"$CI_CONFIG")
    CI_NAMESPACE=$(jq -r .namespace <<<"$CI_CONFIG")
    # The cluster's budget holds every worker at its saved size side by side.
    local budget
    budget=$(jq -r '[.workers, .workers * .worker_cpus, .workers * .worker_memory_mib] | @tsv' <<<"$CI_CONFIG")
    read -r CI_WORKERS CI_CPUS CI_MEMORY_MIB <<<"$budget"
}
host() {
    if [[ ${ACACIA_HOST_SUPERVISED:-0} == 1 ]]; then command "$@"
    else ci _host "${ACACIA_CI_HOST_TIMEOUT:-90}" raw - "$@"; fi
}
# engine_select sets engine to the host's container engine, as containers/engine
# picks it. Only host-side recipes call it: a worker's copy of these recipes has
# no containers/engine to source.
engine_select() {
    [[ -z ${engine:-} ]] || return 0
    # shellcheck source=containers/engine
    source "$CI_RECIPES/../../../containers/engine"
    container_engine
}
engine() { engine_select; host "$engine" "$@"; }
kube() { host kubectl --kubeconfig "$(jq -r .kubeconfig <<<"$CI_CONFIG")" --context "kind-$CI_CLUSTER" --request-timeout=30s "$@"; }
kind() { engine_select; KIND_EXPERIMENTAL_PROVIDER=$engine ACACIA_CI_HOST_TIMEOUT=${ACACIA_CI_HOST_TIMEOUT:-240} host "$(jq -r .kind <<<"$CI_CONFIG")" "$@"; }
pods_owned() {
    jq -e --arg owner "$CI_OWNER" --arg run "$1" 'all(.items[]; .metadata.labels["acacia.ci.owner"] == $owner and .metadata.labels["acacia.ci.run"] == $run)' <<<"$2" >/dev/null || die "Pods belong to another run or CI state"
}
run_dir() {
    name_check "$1"
    CI_RUN=$CI_STATE/runs/$1
    [[ -f $CI_RUN/input/spec.json ]] || die "unknown run: $1"
    CI_SPEC=$(cat "$CI_RUN/input/spec.json")
}
worker_spec() {
    jq -n --arg backend "$1" --argjson config "$CI_CONFIG" --argjson spec "$CI_SPEC" \
        --arg contract "$(jq -r .input_sha256 "$CI_RUN/contract.json")" --arg ttl "$CI_CACHE_TTL" \
        --argjson caches "$CI_DOWNLOAD_CACHES" -f "$CI_RECIPES/worker-spec.jq"
}
receipt_check() {
    jq -e -s -L "$CI_RECIPES" --argjson spec "$CI_SPEC" --arg contract "$(jq -r .input_sha256 "$CI_RUN/contract.json")" 'include "evidence"; length==1 and (.[0]|valid_receipt($spec;$contract))' "$CI_RUN/retained.json" >/dev/null
}
owned() { [[ $1 == "$CI_OWNER" ]] || die "resource belongs to another CI state"; }
node_owned() {
    local node
    node=$(ci _container-observe "$CI_CLUSTER-control-plane" "$CI_STATE/node-read.json") || die "cannot inspect cluster node"
    [[ $(jq -r .state <<<"$node") != unknown ]] || die "cluster node state is unknown"
    [[ $(jq -r .state <<<"$node") != absent ]] || return 1
    jq -e --arg state "$CI_STATE" '.container.Mounts | any(.Destination == "/acacia-ci" and .Source == $state)' <<<"$node" >/dev/null || die "cluster is not backed by this state directory"
}
inventory() (
    local directory=$1 exclude=${2:-} path temporary hash bytes before after
    [[ -d $directory && ! -L $directory ]] || exit 1
    temporary=$(mktemp -d) || exit 1
    trap 'rm -rf -- "$temporary"' EXIT
    list() {
        if [[ -n $exclude ]]; then find "$directory" -mindepth 1 -path "$directory/$exclude" -prune -o -print0
        else find "$directory" -mindepth 1 -print0; fi
    }
    list >"$temporary/names" || exit 1
    LC_ALL=C sort -z "$temporary/names" >"$temporary/sorted" || exit 1
    : >"$temporary/files"
    while IFS= read -r -d '' path; do
        [[ ${path#"$directory"/} != "$exclude" ]] || continue
        [[ ! -L $path ]] || die "result contains a symlink: $path"
        [[ ! -d $path ]] || continue
        [[ -f $path ]] || die "unsupported or missing result file: $path"
        before=$(stat -c '%d:%i:%s:%y:%z' -- "$path") || exit 1
        hash=$(digest "$path") || exit 1
        bytes=$(stat -c %s -- "$path") || exit 1
        after=$(stat -c '%d:%i:%s:%y:%z' -- "$path") || exit 1
        [[ $before == "$after" && $bytes =~ ^[0-9]+$ ]] || die "result changed during inventory: $path"
        jq -nc --arg path "${path#"$directory"/}" --arg sha256 "$hash" --argjson bytes "$bytes" '{path:$path,sha256:$sha256,bytes:$bytes}' >>"$temporary/files" || exit 1
    done <"$temporary/sorted"
    list >"$temporary/after" || exit 1
    LC_ALL=C sort -z "$temporary/after" >"$temporary/after-sorted" || exit 1
    cmp -s "$temporary/sorted" "$temporary/after-sorted" || die "result entries changed during inventory"
    cat "$temporary/files"
)

# Runtime diagnostics have a separate 1 MiB cap per stream. A long single
# line is bounded too; --tail alone cannot enforce a byte reservation.
retained_log() {
    local destination=$1
    shift
    case $1 in
        kube) shift; set -- kubectl --kubeconfig "$(jq -r .kubeconfig <<<"$CI_CONFIG")" --context "kind-$CI_CLUSTER" --request-timeout=30s "$@" ;;
        ci) shift; set -- just --tempdir /tmp --justfile "$CI_RECIPES/mod.just" "$@" ;;
        engine) shift; engine_select; set -- "$engine" "$@" ;;
    esac
    local code=0
    if [[ ${ACACIA_HOST_SUPERVISED:-0} == 1 ]]; then ci _host-exec log "$destination" "$@" || code=$?
    else ci _host "${ACACIA_CI_HOST_TIMEOUT:-30}" log "$destination" "$@" || code=$?; fi
    atomic "$destination.operation.json" jq -n --argjson code "$code" '{exit_code:$code,complete:($code==0)}' || return 1
    return "$code"
}
