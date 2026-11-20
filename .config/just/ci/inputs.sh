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

# Copy only an archive bound by a successful immutable producer receipt.
freeze_artifacts() (
    local producer=$1 input=$2 receipt attempt archive expected
    run_dir "$producer"
    receipt_check || die "producer has no valid retained receipt: $producer"
    receipt=$(cat "$CI_RUN/retained.json")
    jq -e '.outcome == "passed" and (.attempts|length) == 1 and .attempts[0].artifacts.missing == []' <<<"$receipt" >/dev/null || die "producer must have one successful artifact attempt"
    attempt=$(jq -r '.attempts[0].attempt' <<<"$receipt")
    name_check "$attempt"
    archive=$CI_RUN/results/$attempt/artifacts.tar
    expected=$(jq -er '.attempts[0].artifacts.sha256' <<<"$receipt")
    jq -e --arg path "$attempt/artifacts.tar" --arg hash "$expected" 'any(.files[]; .path==$path and .sha256==$hash)' <<<"$receipt" >/dev/null || die "archive is not in retained inventory"
    [[ -f $archive && ! -L $archive ]] || die "producer archive is missing"
    cp -- "$archive" "$input/artifacts.tar"
    [[ $(digest "$input/artifacts.tar") == "$expected" ]] || die "producer archive changed"
    cp "$CI_RUN/retained.json" "$input/producer-receipt.json"
    jq -n --arg run "$producer" --arg hash "$expected" --arg receipt "$(digest "$input/producer-receipt.json")" \
        --argjson bytes "$(stat -c %s "$input/artifacts.tar")" --argjson source "$(jq .source <<<"$receipt")" '{run:$run,sha256:$hash,bytes:$bytes,receipt_sha256:$receipt,source:$source}'
)

extract_artifacts() {
    local input=$1 destination=$2 member
    [[ $(digest "$input/artifacts.tar") == "$(jq -r .artifacts_from.sha256 <<<"$spec")" ]] || die "artifact input digest mismatch"
    [[ $(digest "$input/producer-receipt.json") == "$(jq -r .artifacts_from.receipt_sha256 <<<"$spec")" ]] || die "producer receipt changed"
    (( $(stat -c %s "$input/artifacts.tar") <= $(jq -r .disk_mib <<<"$spec") * 1048576 )) || die "artifact input exceeds worker disk budget"
    tar -tf "$input/artifacts.tar" >"$output_control/artifact-members"
    while IFS= read -r member; do relative_check "$member"; done <"$output_control/artifact-members"
    tar -tvf "$input/artifacts.tar" >"$output_control/artifact-types"
    awk 'substr($0,1,1) != "-" && substr($0,1,1) != "d" {exit 1}' "$output_control/artifact-types" || die "artifact archive contains links or special files"
    mkdir -p "$destination"
    tar -xf "$input/artifacts.tar" -C "$destination" --no-same-owner --no-same-permissions --keep-old-files
}
