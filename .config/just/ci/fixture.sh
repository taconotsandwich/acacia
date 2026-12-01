#!/usr/bin/env bash
# Runtime fixtures use the same sealed input and result schemas as workers.
source "$CI_RECIPES/inputs.sh"
fixture_input() {
    local name=$1 backend=$2 directory=$CI_STATE/runs/$1
    mkdir -p "$directory/input/recipes" "$directory/results"
    printf fixture >"$directory/input/source.tar"
    printf fixture >"$directory/input/bootstrap"
    printf fixture >"$directory/input/recipes/mod.just"
    if [[ ! -f $directory/input/spec.json ]]; then
        jq -n --arg id "$name" --arg backend "$backend" '{id:$id,backend:$backend,cpus:1,memory_mib:1024,disk_mib:1024,output_mib:1,deadline:30,cache_prefix:"fixture"}' >"$directory/input/spec.json"
    fi
    atomic "$directory/input/spec.json" jq --arg hash "$(digest "$directory/input/source.tar")" '
      . + {schema:1,source:{mode:"commit",revision:("b"*40),sha256:$hash},image:("worker@sha256:"+("a"*64)),iterations:1,command:["true"],tiers:[],skip_tiers:[],only:[],artifacts:[]}' "$directory/input/spec.json"
    seal_input "$directory/input"
}

# A stub engine answers under both names, whichever containers/engine picks.
engine_stub() {
    chmod +x "$1"
    ln -s "${1##*/}" "${1%/*}/podman"
    ln -s "${1##*/}" "${1%/*}/docker"
}

fixture_result() {
    local name=$1 attempt=${2:-attempt} outcome=${3:-passed} directory=$CI_STATE/runs/$1 contract
    if [[ -f $directory/launch.json && $(jq -r .backend "$directory/input/spec.json") == container ]]; then attempt=$(jq -r .execution_attempt "$directory/launch.json"); fi
    mkdir -p "$directory/results/$attempt"
    contract=$(jq -r .input_sha256 "$directory/contract.json")
    atomic "$directory/results/$attempt/started.json" jq -n --arg run "$name" --arg attempt "$attempt" --arg contract "$contract" '{schema:1,run:$run,attempt:$attempt,input_sha256:$contract,started:1}'
    atomic "$directory/results/$attempt/result.json" jq \
      --arg attempt "$attempt" --arg contract "$contract" --arg outcome "$outcome" '
      {schema:1,run:.id,attempt:$attempt,source:.source,image:.image,
       input_sha256:$contract,outcome:$outcome,started:1,finished:2,artifacts:null,
       cpu_accounting:null,io_accounting:null,pressure_accounting:null,
       phases:{unpack_seconds:0,plan_seconds:0,workload_seconds:1,artifacts_seconds:0},
       metrics:[{command:.command,command_outcome:"passed",exit_code:0,cleanup_forced:false}],
       supervision:{timed_out:false,exit_code:0,deadline_seconds:.deadline,elapsed_seconds:1}
      }' "$directory/input/spec.json"
}
