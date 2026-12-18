# --recreate additionally replaces idle cluster nodes to check persistent storage.
# Exercise real verifier dependencies, caching, queueing and failures on both backends.
[group("validation")]
verify *args:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    recreate=false
    if (($#)); then [[ $# == 1 && $1 == --recreate ]] || die "usage: just ci verify [--recreate]"; recreate=true; fi
    name=$(identity verify); directory=$CI_STATE/checks/$name
    mkdir -p "$directory"
    ci _fixture "$directory/source"
    report=$directory/result.json
    jq -n --arg id "$name" '{id:$id,checks:[],complete:false}' | atomic "$report"
    record() {
        jq --arg label "$1" --argjson runs "$2" '.checks += [{check:$label,runs:$runs}]' "$report" | atomic "$report"
        printf 'verified %s\n' "$1" >&2
    }
    verify_run() {
        local run=$1 expected=$2 result
        result=$(ci wait "$run" --timeout 300) || true
        [[ $(jq -r .outcome <<<"$result") == "$expected" ]] || die "expected $expected for $run: $result"
        ci cleanup "$run" >/dev/null
    }
    submit() { ci submit --root "$directory/source" --cpus 1 --memory-mib 1024 --deadline 180 --cache-prefix "$name" "$@" | jq -r .id; }
    first=$(submit --tier pilot --artifact report.txt)
    verify_run "$first" passed
    record 'verifier dependencies and retained artifacts' "[\"$first\"]"
    pair=()
    for index in 1 2; do
        run=$(submit --tier pilot --artifact report.txt)
        ci resume "$run" >/dev/null
        pair+=("$run")
    done
    windows='[]'
    for run in "${pair[@]}"; do
        verify_run "$run" passed
        stats=("$CI_STATE/runs/$run"/results/*/sccache.json)
        jq -e '[.stats.cache_hits.counts[]] | add > 0' "${stats[0]}" >/dev/null || die "independent worker did not reuse the compiler cache"
        windows=$(jq -c --slurpfile result "$CI_STATE/runs/$run/retained.json" '. + [$result[0].attempts[0] | {started,finished}]' <<<"$windows")
    done
    jq -e '(map(.started)|max) < (map(.finished)|min)' <<<"$windows" >/dev/null || die "independent workers did not overlap"
    record 'concurrent isolated workers share cached compilation' "$(jq -cn --args '$ARGS.positional' -- "${pair[@]}")"
    for backend in kubernetes container; do
        record "$backend bounds collection and reconciles uncertain removal" "$(ci _verify-controller "$directory/source" "$backend" "$name")"
        record "$backend reconciles stalled submissions and preserves cancellation intent" "$(ci _verify-submission "$directory/source" "$backend" "$name")"
        record "$backend bounds stdout, stderr, detached and late pipe holders" "$(ci _verify-pipes "$directory/source" "$backend" "$name")"
        run=$(submit --backend "$backend" --artifact report.txt --command bash -c 'printf "failure evidence\n" > report.txt; printf "failure log\n"; exit 7')
        verify_run "$run" failed
        record "$backend failure retains artifacts" "[\"$run\"]"
        run=$(ci _verify-output "$directory/source" "$backend" "$name")
        record "$backend bounds fast output while retaining overflow evidence" "[\"$run\"]"
        run=$(submit --backend "$backend" --deadline 2 --command bash -c 'printf "timeout evidence\n"; sleep 120')
        verify_run "$run" timed-out
        record "$backend deadline retains logs" "[\"$run\"]"
        run=$(submit --backend "$backend" --command bash -c 'printf "cancel evidence\n"; sleep 120')
        until=$((SECONDS+120))
        while :; do
            logs=("$CI_STATE/runs/$run"/results/*/workload-0.log)
            if ((${#logs[@]})) && grep -q 'cancel evidence' "${logs[0]}"; then break; fi
            ((SECONDS < until)) || die "cancellation fixture did not start: $run"
            sleep 0.5
        done
        ci cancel "$run" >/dev/null
        verify_run "$run" cancelled
        record "$backend cancellation retains evidence" "[\"$run\"]"
    done
    record 'terminal orphan Pods retain cancellation evidence and release capacity' "$(ci _verify-orphan "$directory/source" "$name")"
    run=$(submit --memory-mib 192 --command bash -c 'printf "OOM evidence\n"; awk '\''BEGIN {while (1) a[++i] = sprintf("%01024d",i)}'\''')
    verify_run "$run" infrastructure-failed
    record 'memory exhaustion is an infrastructure failure' "[\"$run\"]"
    # Each submission exits before waiting. All three request the full worker
    # CPU budget, so drain's reconciliation must serialize both backends.
    queued=()
    for backend in kubernetes container kubernetes; do
        queued+=("$(submit --backend "$backend" --cpus "$CI_CPUS" --command bash -c 'printf "queued worker\n"; sleep 8')")
    done
    ci drain
    windows='[]'
    for run in "${queued[@]}"; do
        jq -e '.outcome == "passed"' "$CI_STATE/runs/$run/retained.json" >/dev/null
        [[ -f $CI_STATE/runs/$run/cleaned.json ]] || die "drain did not clean queued run"
        windows=$(jq -c --slurpfile result "$CI_STATE/runs/$run/retained.json" '. + [$result[0].attempts[0] | {started,finished}]' <<<"$windows")
    done
    jq -e 'sort_by(.started) | .[0].finished <= .[1].started and .[1].finished <= .[2].started' <<<"$windows" >/dev/null || die "queued workers exceeded the shared budget"
    record 'queue progresses across disconnected submitters and backends' "$(jq -cn --args '$ARGS.positional' -- "${queued[@]}")"
    if $recreate; then
        before=$(digest "$CI_STATE/runs/$first/retained.json")
        ci down
        ci up >/dev/null
        [[ $before == "$(digest "$CI_STATE/runs/$first/retained.json")" ]] || die "cluster recreation changed retained results"
        run=$(submit --tier pilot --artifact report.txt)
        verify_run "$run" passed
        stats=("$CI_STATE/runs/$run"/results/*/sccache.json)
        jq -e '[.stats.cache_hits.counts[]] | add > 0' "${stats[0]}" >/dev/null || die "compiler cache did not survive cluster recreation"
        record 'cluster recreation preserves results, images and cache' "[\"$run\"]"
    fi
    jq --arg first "$first" '.complete=true | .source_run=$first' "$report" | atomic "$report"
    cat "$report"

[private]
_verify-output root backend prefix:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    spec=$(ci submit --root "$1" --backend "$2" --cache-prefix "$3" --cpus 1 --memory-mib 1024 \
        --disk-mib 1024 --output-mib 1 --deadline 30 --command bash -c 'head -c 33554432 /dev/zero; sleep 30')
    run=$(jq -r .id <<<"$spec")
    result=$(ci wait "$run" --timeout 180) || true
    jq -e '.outcome == "infrastructure-failed" and (.attempts|length) > 0 and all(.attempts[]; .outcome == "infrastructure-failed" and (.error|contains("output")))' <<<"$result" >/dev/null || die "output overflow was not reported: $run"
    for path in "$CI_STATE/runs/$run"/results/*/result.json; do
        directory=${path%/result.json}
        jq -e '.truncated == true' "$directory/output-overflow.json" >/dev/null
        (( $(du -sb "$directory" | cut -f1) < 1048576 )) || die "worker exceeded retained-output reservation: $run"
    done
    ci cleanup "$run" >/dev/null
    printf '%s\n' "$run"

[private]
_fixture directory:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    directory=$1
    mkdir -p "$directory/src" "$directory/tests" "$directory/.config/just" "$directory/checker/src"
    cat >"$directory/Cargo.toml" <<'TOML'
    [package]
    name = "acacia-ci-probe"
    version = "0.1.0"
    edition = "2021"

    [workspace]
    members = ["checker"]
    resolver = "2"
    TOML
    cat >"$directory/checker/Cargo.toml" <<'TOML'
    [package]
    name = "acacia-dev-check"
    version = "0.1.0"
    edition = "2021"
    TOML
    cat >"$directory/checker/src/main.rs" <<'RUST'
    fn main() {
        assert_eq!(std::env::args().skip(1).collect::<Vec<_>>(), ["check", "environment"]);
        println!("[]");
    }
    RUST
    printf 'version = 4\n[[package]]\nname = "acacia-ci-probe"\nversion = "0.1.0"\n\n[[package]]\nname = "acacia-dev-check"\nversion = "0.1.0"\n' >"$directory/Cargo.lock"
    printf 'pub fn answer() -> u32 { 42 }\n' >"$directory/src/lib.rs"
    cat >"$directory/tests/smoke.rs" <<'RUST'
    #[test]
    fn runs() {
        assert_eq!(acacia_ci_probe::answer(), 42);
        std::fs::write("report.txt", "verified\n").unwrap();
        std::thread::sleep(std::time::Duration::from_secs(8));
    }
    RUST
    printf 'target/\nreport.txt\n' >"$directory/.gitignore"
    cat >"$directory/justfile" <<'JUST'
    set positional-arguments
    import ".config/just/environment.just"
    check *args:
        #!/usr/bin/env bash
        exec .config/just/run-steps justfile check "$@"
    plan *args:
        #!/usr/bin/env bash
        exec .config/just/run-steps justfile plan "$@"
    # The full engine profile a tier run names.
    [private, metadata("engine-profile=resolve")]
    engine-profile selector="" covering="[]":
        @test "$1" = full
        @printf '%s\n' '{"source":"given","selector":"full","label":"full","full":true,"requested":[],"enabled":["acacia-core"],"enabled_csv":"acacia-core","managed_defines":"","dotnet_output_root":""}'
    # Build the pilot library.
    [private, group("pilot")]
    [metadata("id=pilot.build", "timeout=120", "host=any")]
    build:
        cargo build --offline --locked --lib
    # Exercise the pilot library and retain its report.
    [private, group("pilot")]
    [metadata("id=pilot.test", "timeout=120", "host=any", "kind=libtest")]
    test: build
        cargo test --offline --locked --test smoke
    JUST
    cp "$CI_RECIPES/../run-steps" "$CI_RECIPES/../run-steps-exec" \
        "$CI_RECIPES/../run-steps-environment" "$CI_RECIPES/../fixture-env.json" \
        "$CI_RECIPES/../environment.just" "$directory/.config/just/"
    git init --quiet --template= "$directory"
    git -C "$directory" add .
    git -C "$directory" -c user.name='CI fixture' -c user.email=ci@example.invalid commit --quiet -m 'Create verification fixture'
