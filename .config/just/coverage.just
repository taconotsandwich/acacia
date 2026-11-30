# llvm-cov matches absolute paths, so the pattern starts at this checkout; a
# checkout under a test/ directory would otherwise ignore every file.
coverage-ignore := '^' + replace_regex(justfile_directory(), '[\\.+*?()|\[\]{}^$]', '\$0') + '(/.*)?(bindings/output/|crates/acacia-bindgen/|-derive/|/tests?/)'

# Collect Rust or dotnet coverage; check enforces the floor, html and open render reports.
[group("quality")]
coverage *args: (local-ready "jq")
    #!/usr/bin/env bash
    set -euo pipefail
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} coverage "$0" "$@"; done
    usage() {
        echo 'usage: just coverage [rust|dotnet|check|html|open] [<tier>...] [--only <text>]... [--step <id>]...' >&2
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
        --*) usage ;;
        *) tiers+=("$1"); shift ;;
        esac
    done
    [ "${#tiers[@]}" -ne 0 ] || tiers=({{host-tiers}})
    cross_tiers=({{cross-tiers}})
    cross_skips=()
    for tier in "${cross_tiers[@]}"; do cross_skips+=(--skip-tier "$tier"); done

    not_in_report() {
        local pinned ids
        pinned=$(just --dump --dump-format json | jq -r '
            .. | objects
            | select(.attributes? and (.attributes | tostring | contains("CARGO_TARGET_DIR")))
            | .namepath
        ') || return
        ids=$(just plan "$@" --kind libtest --kind nextest --json | jq -r --arg pinned "$pinned" '
            ($pinned | split("\n") | map(select(. != ""))) as $recipes
            | [.steps[]
               | select(.recipe as $recipe | $recipes | index($recipe))
               | .id]
            | join(", ")
        ') || return
        [ -z "$ids" ] || printf 'not in the coverage report: %s\n' "$ids"
    }

    if [ "$action" = dotnet ]; then
        mkdir -p coverage/dotnet
        exec just check "${tiers[@]}" "${cross_skips[@]}" --kind dotnet "${filters[@]}" \
            --env "VSTestCollect=XPlat Code Coverage" --env "VSTestSetting=$PWD/dotnet/coverlet.runsettings" \
            --env "VSTestResultsDirectory=$PWD/coverage/dotnet" --keep-going --log-dir target/coverage/logs/dotnet
    fi

    not_covered=$(not_in_report "${tiers[@]}" "${cross_skips[@]}" "${filters[@]}")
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
    # The report finds the profiles and objects through the same variables.
    while IFS= read -r pair; do export "$pair"; done <<<"$coverage_env"
    set +e
    just _coverage-report --lcov --output-path coverage/rust/lcov.info
    lcov_status=$?
    just _coverage-report --summary-only > coverage/rust/summary.txt
    summary_status=$?
    set -e
    if [ "$summary_status" -eq 0 ]; then cat coverage/rust/summary.txt; fi
    report_status=0
    case "$action" in
    check)
        set +e
        just _coverage-report --summary-only --fail-under-lines 66
        report_status=$?
        set -e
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

[private]
_coverage-report *args:
    @CARGO_TARGET_DIR="$PWD/target/coverage" cargo llvm-cov report --failure-mode all --ignore-filename-regex {{ quote(coverage-ignore) }} "$@" --locked
