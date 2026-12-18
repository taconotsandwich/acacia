# llvm-cov matches absolute paths, so the pattern starts at this checkout; a
# checkout under a test/ directory would otherwise ignore every file.
coverage-ignore := '^' + replace_regex(justfile_directory(), '[\\.+*?()|\[\]{}^$]', '\$0') + '(/.*)?(bindings/output/|crates/acacia-bindgen/|-derive/|/tests?/)'

# Collect Rust or dotnet coverage at core unless a profile is named; check enforces the floor, html and open render reports.
[group("quality")]
coverage *args: (local-ready "jq")
    #!/usr/bin/env bash
    set -euo pipefail
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} coverage "$0" "$@"; done
    usage() {
        echo 'usage: just coverage [rust|dotnet|check|html|open] [<tier>...] [--only <text>]... [--step <id>]... [--engine-profile <selector>]' >&2
        exit 2
    }
    action=rust
    case "${1-}" in rust|dotnet|check|html|open) action=$1; shift ;; esac
    tiers=()
    filters=()
    while [ "$#" -gt 0 ]; do
        case "$1" in
        --only|--step)
            [ "$#" -ge 2 ] || usage
            filters+=("$1" "$2")
            shift 2
            ;;
        --only=*|--step=*) filters+=("$1"); shift ;;
        --engine-profile)
            [ "$#" -ge 2 ] || usage
            [ -n "${2//[[:space:]]/}" ] || { echo 'coverage: --engine-profile must not be empty' >&2; exit 2; }
            filters+=("$1" "$2")
            shift 2
            ;;
        --engine-profile=*)
            profile_arg=${1#--engine-profile=}
            [ -n "${profile_arg//[[:space:]]/}" ] || { echo 'coverage: --engine-profile must not be empty' >&2; exit 2; }
            filters+=("$1")
            shift
            ;;
        --*) usage ;;
        *) tiers+=("$1"); shift ;;
        esac
    done
    [ "${#tiers[@]}" -ne 0 ] || tiers=({{host-tiers}})
    cross_tiers=({{cross-tiers}})
    cross_skips=()
    for tier in "${cross_tiers[@]}"; do cross_skips+=(--skip-tier "$tier"); done

    not_in_report() {
        local plan_json=$1 pinned ids
        pinned=$(just --dump --dump-format json | jq -r '
            .. | objects
            | select(.attributes? and (.attributes | tostring | contains("CARGO_TARGET_DIR")))
            | .namepath
        ') || return
        ids=$(jq -r --arg pinned "$pinned" '
            ($pinned | split("\n") | map(select(. != ""))) as $recipes
            | [.steps[]
               | select(.recipe as $recipe | $recipes | index($recipe))
               | .id]
            | join(", ")
        ' <<<"$plan_json") || return
        [ -z "$ids" ] || printf 'not in the coverage report: %s\n' "$ids"
    }

    describe_profile() {
        jq -r '
            .engine_profile | if . == null then "" else
                (.enabled | length) as $n
                | ($n | tostring) + " package" + (if $n == 1 then "" else "s" end) as $pkgs
                | if .label == .source then "\(.label) (\($pkgs))"
                  else "\(.label) (\(.source), \($pkgs))" end
            end
        ' <<<"$1"
    }

    if [ "$action" = dotnet ]; then
        mkdir -p coverage/dotnet
        exec just check "${tiers[@]}" "${cross_skips[@]}" --kind dotnet "${filters[@]}" \
            --env "VSTestCollect=XPlat Code Coverage" --env "VSTestSetting=$PWD/dotnet/coverlet.runsettings" \
            --env "VSTestResultsDirectory=$PWD/coverage/dotnet" --keep-going --log-dir target/coverage/logs/dotnet
    fi

    plan_json=$(just plan "${tiers[@]}" "${cross_skips[@]}" "${filters[@]}" --kind libtest --kind nextest --json)
    profile_desc=$(describe_profile "$plan_json")
    not_covered=$(not_in_report "$plan_json")
    # Only the chosen test steps build instrumented, through --env: the check
    # itself, its generators, probes and producers build as they always do.
    # Producers that stage the import worker beside the steps' test
    # executables locate them through ACACIA_CHECK_STEP_ENV.
    coverage_env=$(
        set -e
        export CARGO_TARGET_DIR="$PWD/target/coverage"
        show_env=$(cargo llvm-cov show-env --sh)
        eval "$show_env"
        export CARGO_TARGET_DIR="$CARGO_LLVM_COV_TARGET_DIR"
        export CARGO_PROFILE_DEV_DEBUG=0
        cargo llvm-cov clean --workspace >&2
        for name in CARGO_TARGET_DIR CARGO_PROFILE_DEV_DEBUG \
            $(sed -n 's/^export \([A-Za-z_][A-Za-z0-9_]*\)=.*/\1/p' <<<"$show_env"); do
            printf '%s=%s\n' "$name" "${!name}"
        done
    )
    step_env=()
    while IFS= read -r pair; do step_env+=(--env "$pair"); done <<<"$coverage_env"
    mkdir -p coverage/rust
    set +e
    just check "${tiers[@]}" "${cross_skips[@]}" --kind libtest --kind nextest "${filters[@]}" "${step_env[@]}" \
        --keep-going --log-dir target/coverage/logs/rust
    run_status=$?
    set -e
    [ -z "$not_covered" ] || printf '%s\n' "$not_covered"
    set +e
    just _coverage-merge
    merge_status=$?
    set -e
    if [ "$merge_status" -ne 0 ]; then
        [ "$run_status" -eq 0 ] || exit "$run_status"
        exit "$merge_status"
    fi
    # The report finds the profiles and objects through the same variables.
    while IFS= read -r pair; do export "$pair"; done <<<"$coverage_env"
    set +e
    just _coverage-report --lcov --output-path coverage/rust/lcov.info
    lcov_status=$?
    just _coverage-report --summary-only > coverage/rust/summary.txt
    summary_status=$?
    set -e
    if [ "$summary_status" -eq 0 ]; then
        [ -z "$profile_desc" ] || printf 'coverage: engine profile %s\n' "$profile_desc" >> coverage/rust/summary.txt
        cat coverage/rust/summary.txt
    fi
    report_status=0
    case "$action" in
    check)
        set +e
        just _coverage-report --summary-only --fail-under-lines 66
        report_status=$?
        set -e
        if [ "$report_status" -eq 0 ]; then
            printf 'coverage: line floor 66%% met%s\n' "${profile_desc:+ for engine profile $profile_desc}"
        elif [ "$summary_status" -eq 0 ]; then
            printf 'coverage: line floor 66%% failed%s\n' "${profile_desc:+ for engine profile $profile_desc}" >&2
        fi
        ;;
    html|open)
        set +e
        just _coverage-report --html --output-dir coverage/rust/html
        report_status=$?
        set -e
        ;;
    esac
    if [ "$action" = open ] && [ "$report_status" -eq 0 ]; then
        set +e
        case "$(uname -s)" in Darwin) open coverage/rust/html/index.html ;; *) xdg-open coverage/rust/html/index.html ;; esac
        report_status=$?
        set -e
    fi
    [ "$run_status" -eq 0 ] || exit "$run_status"
    [ "$lcov_status" -eq 0 ] || exit "$lcov_status"
    [ "$summary_status" -eq 0 ] || exit "$summary_status"
    exit "$report_status"

# Merge the run's raw profiles once, into one indexed profile. llvm-profdata
# merges on one thread per CPU unless told otherwise, each holding its own
# copy of the merged profile, and a full run ran out of memory that way; the
# host profile's cargo jobs bound it as they bound a build. The merged
# profile replaces the raw ones under a .profraw name, the only files
# cargo llvm-cov report collects; llvm-profdata reads a profile by its
# header, so each report merges that one input.
[private]
_coverage-merge:
    #!/usr/bin/env bash
    set -euo pipefail
    . {{ quote(justfile_directory() / ".config/just/host-profile") }} {{ quote(justfile_directory()) }}
    target="$PWD/target/coverage"
    mapfile -d '' raw < <(find "$target" -maxdepth 1 -name '*.profraw' -print0 | sort -z)
    if [ "${#raw[@]}" -eq 0 ]; then
        echo "coverage: no profiles in $target; no selected test ran" >&2
        exit 1
    fi
    sysroot=$(rustc --print sysroot)
    host=$(rustc -vV | sed -n 's/^host: //p')
    profdata=${LLVM_PROFDATA:-"$sysroot/lib/rustlib/$host/bin/llvm-profdata"}
    list="$target/profiles.txt"
    printf '%s\n' "${raw[@]}" > "$list"
    merged="$target/merged.profdata"
    "$profdata" merge -sparse -failure-mode=all "-num-threads=$CARGO_BUILD_JOBS" -f "$list" -o "$merged"
    rm -f -- "${raw[@]}" "$list"
    mv -- "$merged" "$target/merged.profraw"
    printf 'coverage: merged %s profiles on %s threads\n' "${#raw[@]}" "$CARGO_BUILD_JOBS" >&2

[private]
_coverage-report *args:
    @CARGO_TARGET_DIR="$PWD/target/coverage" cargo llvm-cov report --failure-mode all --ignore-filename-regex {{ quote(coverage-ignore) }} "$@" --locked
