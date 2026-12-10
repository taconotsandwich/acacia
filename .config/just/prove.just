# Run kani and miri as verifier steps; mutants accepts diff, package, render and sweep scopes.
[group("quality")]
prove +args: vendor-ready (local-ready "dotnet" "chrome-for-testing" "node" "jq" "mold" "pkgconf" "ffmpeg" "valgrind"
    "libclang" "nasm")
    #!/bin/sh
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} prove "$0" "$@"; done
    usage() {
        echo 'usage: just prove kani|miri [--engine-profile <selector>]' >&2
        echo '       just prove mutants [diff|package|render|sweep] [OPTIONS]' >&2
        exit 2
    }
    action=${1-}
    [ -n "$action" ] || usage
    shift
    case "$action" in
    kani|miri)
        profile_given=0
        profile_selector=
        while [ "$#" -gt 0 ]; do
            case "$1" in
            --engine-profile)
                [ "$#" -ge 2 ] || usage
                profile_given=1
                profile_selector=$2
                shift 2
                ;;
            --engine-profile=*)
                profile_given=1
                profile_selector=${1#--engine-profile=}
                shift
                ;;
            *) usage ;;
            esac
        done
        if [ "$profile_given" -eq 1 ]; then
            case "$profile_selector" in
            *[![:space:]]*) ;;
            *) echo 'prove: --engine-profile must not be empty' >&2; exit 2 ;;
            esac
        fi
        step=kani.classification
        [ "$action" = kani ] || step=soundness.miri
        set --
        for tier in {{cross-tiers}}; do set -- "$@" --skip-tier "$tier"; done
        if [ "$profile_given" -eq 1 ]; then
            set -- "$@" --engine-profile "$profile_selector"
        fi
        exec just check {{host-tiers}} "$@" --step "$step"
        ;;
    mutants)
        # cargo-mutants builds and tests with the tools `just check` has.
        . {{ quote(justfile_directory() / ".config/just/local-env") }}
        acacia_local_env {{ quote(justfile_directory()) }}
        exec cargo run --quiet -p acacia-dev-check --locked -- mutants --host-tiers "{{host-tiers}}" --cross-tiers "{{cross-tiers}}" "$@"
        ;;
    *) usage ;;
    esac
