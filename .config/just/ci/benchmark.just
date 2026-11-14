# Compare both backends with the same frozen input, cold cache and warm workers.
benchmark run:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; run_dir "$1"
    name=$(identity bench); path=$CI_STATE/benchmarks/$name.json
    jq -n --arg id "$name" --arg source "$1" '{id:$id,source_run:$source,runs:[],complete:false}' | atomic "$path"
    for backend in container kubernetes; do
        prefix=$name-$backend
        for temperature in cold-worker shared-cache-worker; do
            spec=$(ci _repeat "$1" "$backend" "$prefix" 2)
            run=$(jq -r .id <<<"$spec")
            started=$(now)
            ci resume "$run" >/dev/null
            result=$(ci wait "$run" --timeout "$(jq '.deadline+300' <<<"$spec")") || true
            [[ $(jq -r .terminal <<<"$result") == true ]] || die "benchmark wait interrupted; run $run remains available"
            elapsed=$(jq -n --argjson start "$started" --argjson end "$(now)" '$end-$start')
            cache='[]'
            for file in "$CI_STATE/runs/$run"/results/*/sccache.json; do
                if value=$(jq . "$file"); then cache=$(jq -c --argjson value "$value" '. + [$value]' <<<"$cache"); fi
            done
            jq --argjson spec "$spec" --argjson result "$result" --arg temperature "$temperature" --argjson elapsed "$elapsed" --argjson cache "$cache" \
                '.runs += [{id:$spec.id,backend:$spec.backend,temperature:$temperature,source:$spec.source,image:$spec.image,outcome:$result.outcome,elapsed_seconds:$elapsed,attempts:$result.attempts,cache:$cache}]' "$path" | atomic "$path"
            ci cleanup "$run" >/dev/null
            [[ $(jq -r .outcome <<<"$result") == passed ]] || { cat "$path"; exit 1; }
        done
    done
    jq '.complete=true' "$path" | atomic "$path"
    cat "$path"
