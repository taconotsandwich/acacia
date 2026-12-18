# Run kani and miri as verifier steps; mutants accepts diff, package, render and sweep scopes; each runs at core unless a profile is named.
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
        # No case inside this arm: the step catalog's shell reader follows
        # recipes and reads no case nested in a case arm.
        profile_given=0
        profile_selector=
        while [ "$#" -gt 0 ]; do
            if [ "$1" = --engine-profile ]; then
                [ "$#" -ge 2 ] || usage
                profile_selector=$2
                shift 2
            elif [ "${1#--engine-profile=}" != "$1" ]; then
                profile_selector=${1#--engine-profile=}
                shift
            else
                usage
            fi
            profile_given=1
        done
        if [ "$profile_given" -eq 1 ] && [ -z "$(printf '%s' "$profile_selector" | tr -d '[:space:]')" ]; then
            echo 'prove: --engine-profile must not be empty' >&2
            exit 2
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
