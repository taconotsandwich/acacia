# Runtime reads distinguish absence from failure. Unknown reads keep their
# reservation and retry with capped backoff; no observation timeout releases it.
[private]
_container-observe name record:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    name=$1; record=$2
    mkdir -p "${record%/*}"
    exec 4>"$record.lock"
    flock -w 60 4
    previous='{}'
    [[ ! -f $record ]] || previous=$(cat "$record")
    timestamp=$(date +%s)
    if [[ $(jq -r '.state // ""' <<<"$previous") == unknown ]] && ((timestamp < $(jq -r '.next_retry // 0' <<<"$previous"))); then
        cat "$record"
        exit 0
    fi
    temporary=$(mktemp -d "${record%/*}/read.XXXXXX")
    trap 'rm -rf "$temporary"' EXIT
    state=unknown; object=null; operation=exists; code=0
    # Exit status 1 alone means absent. The name filter matches substrings, so
    # the listing is searched for the name; a failed listing is not absence, so
    # its status 1 becomes 125.
    exists() {
        engine container ls --all --filter "name=$name" --format '{{{{.Names}}' >"$temporary/names" || { code=$?; return $((code == 1 ? 125 : code)); }
        grep -Fqx -- "$name" "$temporary/names"
    }
    if ACACIA_CI_HOST_TIMEOUT=${ACACIA_CI_HOST_TIMEOUT:-15} exists >"$temporary/stdout" 2>"$temporary/error"; then
        operation=inspect
        if ACACIA_CI_HOST_TIMEOUT=${ACACIA_CI_HOST_TIMEOUT:-15} engine container inspect "$name" >"$temporary/object" 2>"$temporary/error"; then
            if object=$(jq -e 'if type == "array" and length == 1 and (.[0].State|type) == "object" then .[0] else error("invalid container inspection") end' "$temporary/object" 2>"$temporary/error"); then state=present; else code=125; object=null; fi
        else code=$?; fi
    else
        code=$?
        if ((code == 1)); then state=absent; fi
    fi
    error=$(head -c 8192 "$temporary/error")
    if [[ $state == unknown ]]; then
        failures=$(( $(jq -r '.consecutive_failures // 0' <<<"$previous") + 1 ))
        exponent=$failures; ((exponent <= 5)) || exponent=5
        delay=$((1 << exponent)); ((delay <= 30)) || delay=30
        jq -n --argjson previous "$previous" --arg name "$name" --arg operation "$operation" --arg error "$error" --argjson code "$code" \
            --argjson checked_at "$timestamp" --argjson failures "$failures" --argjson next_retry "$((timestamp+delay))" '
            {operation:$operation,exit_code:$code,error:$error,at:$checked_at} as $failure |
            {name:$name,state:"unknown",checked_at:$checked_at,next_retry:$next_retry,consecutive_failures:$failures,
             first_error:($previous.first_error // $failure),last_error:$failure,errors:(($previous.errors // []) + [$failure] | .[-16:])}' | atomic "$record"
    else
        jq -n --argjson previous "$previous" --arg name "$name" --arg state "$state" --argjson container "$object" --argjson checked_at "$timestamp" \
            '$previous + {name:$name,state:$state,container:$container,checked_at:$checked_at,next_retry:0,consecutive_failures:0}' | atomic "$record"
    fi
    cat "$record"
