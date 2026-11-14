# Remember observed execution identities even when individual Pod objects
# disappear. A successful verdict requires evidence for every known attempt.
[private]
_execution run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    runtime=$(cat)
    previous='{"attempts":[],"errors":[]}'
    [[ ! -f $CI_RUN/execution.json ]] || previous=$(cat "$CI_RUN/execution.json")
    errors='[]'
    if ! current=$(jq -e '
      if .container != null then
        [.container.Config.Env[]? | select(startswith("ACACIA_ATTEMPT=")) | ltrimstr("ACACIA_ATTEMPT=")] as $ids |
        if ($ids|length)!=1 or (.container.Id|type)!="string" then error("missing container identity") else {container_id:.container.Id,attempts:$ids} end
      else {job_uid:(.job.metadata.uid // null),attempts:[.pods.items[]?.metadata.uid]} end |
      if all(.attempts[]; type=="string" and test("^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$")) and
        (.attempts|length)==(.attempts|unique|length) then . else error("invalid attempt identities") end' <<<"$runtime"); then
        current='{"attempts":[]}'
        errors='["runtime did not provide valid execution identities"]'
    fi
    if [[ -f $CI_RUN/launch.json && $(jq -r .backend <<<"$CI_SPEC") == container ]] && jq -e '.container != null' <<<"$runtime" >/dev/null; then
        expected=$(jq -r .execution_attempt "$CI_RUN/launch.json")
        if ! jq -e --arg expected "$expected" '.attempts == [$expected]' <<<"$current" >/dev/null; then errors=$(jq '. + ["container attempt differs from submission intent"]' <<<"$errors"); fi
    fi
    atomic "$CI_RUN/execution.json" jq -n --argjson before "$previous" --argjson current "$current" --argjson errors "$errors" --argjson runtime "$runtime" '
      $before as $old | $before + $current |
      .attempts=($old.attempts + $current.attempts | unique) |
      .errors=($old.errors + $errors + [
        (if $old.job_uid != null and $current.job_uid != null and $old.job_uid != $current.job_uid then "Job identity changed" else empty end),
        (if $old.container_id != null and $current.container_id != null and $old.container_id != $current.container_id then "container identity changed" else empty end),
        (if $runtime.job != null and $runtime.job.metadata.uid == null then "Job UID is missing" else empty end)] | unique) |
      .job_uid=($current.job_uid // $old.job_uid) | .container_id=($current.container_id // $old.container_id) |
      if (($runtime.job.status.succeeded // 0)+($runtime.job.status.failed // 0)) > (.attempts|length)
      then .errors += ["Job reports attempts whose identities were not observed"] else . end'

[private]
_attempts run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    contract=$(jq -r .input_sha256 "$CI_RUN/contract.json")
    execution=$(cat "$CI_RUN/execution.json")
    expected=$(jq .attempts <<<"$execution")
    errors=$(jq .errors <<<"$execution")
    attempts='[]'; seen='[]'
    issue() { errors=$(jq --arg issue "$1" '. + [$issue]' <<<"$errors"); }
    for directory in "$CI_RUN"/results/*; do
        [[ -d $directory && ${directory##*/} != controller ]] || continue
        attempt=${directory##*/}
        seen=$(jq --arg attempt "$attempt" '. + [$attempt]' <<<"$seen")
        if ! jq -e --arg attempt "$attempt" 'index($attempt) != null' <<<"$expected" >/dev/null; then issue "foreign attempt directory: $attempt"; fi
        if ! value=$(jq -e -s 'if length==1 then .[0] else error("expected one result") end' "$directory/result.json" 2>/dev/null); then issue "missing or malformed result: $attempt"; continue; fi
        if ! jq -e --argjson spec "$CI_SPEC" --arg contract "$contract" --arg attempt "$attempt" -L "$CI_RECIPES" 'include "evidence"; valid_attempt($spec;$contract;$attempt)' <<<"$value" >/dev/null; then
            issue "invalid or foreign attempt result: $attempt"
            continue
        fi
        if ! jq -e -s --arg run "$1" --arg attempt "$attempt" --arg contract "$contract" 'length==1 and (.[0] | .schema==1 and .run==$run and .attempt==$attempt and .input_sha256==$contract)' "$directory/started.json" >/dev/null 2>&1; then issue "missing or invalid attempt start: $attempt"; fi
        if jq -e '.artifacts != null' <<<"$value" >/dev/null; then
            artifact=$(jq .artifacts <<<"$value")
            if ! jq -e '.path=="artifacts.tar" and (.sha256|test("^[a-f0-9]{64}$")) and (.bytes|type)=="number"' <<<"$artifact" >/dev/null ||
                [[ $(digest "$directory/artifacts.tar") != "$(jq -r .sha256 <<<"$artifact")" || $(stat -c %s "$directory/artifacts.tar") != "$(jq -r .bytes <<<"$artifact")" ]]; then issue "artifact receipt differs from retained archive: $attempt"; fi
        fi
        attempts=$(jq --argjson value "$value" '. + [$value]' <<<"$attempts")
    done
    while IFS= read -r attempt; do issue "missing execution attempt: $attempt"; done < <(jq -r --argjson seen "$seen" '. - $seen | .[]' <<<"$expected")
    jq -n --argjson attempts "$attempts" --argjson errors "$errors" '{attempts:$attempts,evidence_errors:($errors|unique)}'
