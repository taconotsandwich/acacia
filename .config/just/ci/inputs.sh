#!/usr/bin/env bash
# The manifest binds the source, specification, bootstrap and frozen recipes.
# Its digest is kept by the controller and passed separately to the worker.
seal_input() {
    local input=$1 files hash
    files=$(inventory "$input" manifest.json | jq -s .) || return 1
    atomic "$input/manifest.json" jq -n --argjson files "$files" '{schema:1,files:$files}' || return 1
    hash=$(digest "$input/manifest.json") || return 1
    atomic "${input%/input}/contract.json" jq -n --arg hash "$hash" '{input_sha256:$hash}'
}

input_check() {
    local input=$1 expected=$2 hash files
    [[ $expected =~ ^[a-f0-9]{64}$ ]] || return 1
    hash=$(digest "$input/manifest.json") || return 1
    [[ $hash == "$expected" ]] || return 1
    files=$(inventory "$input" manifest.json | jq -s .) || return 1
    jq -e --argjson files "$files" '.schema == 1 and (.files|sort_by(.path)) == ($files|sort_by(.path)) and
      ([.files[].path] | index("spec.json") != null and index("source.tar") != null and index("bootstrap") != null and index("recipes/mod.just") != null)' "$input/manifest.json" >/dev/null
}
