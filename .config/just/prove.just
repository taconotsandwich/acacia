# Run kani and miri as verifier steps; mutants accepts diff, package, render and sweep scopes.
[group("quality")]
prove +args: vendor-ready (local-ready "dotnet" "chrome-for-testing" "node" "jq" "mold" "pkgconf" "ffmpeg" "valgrind"
    "libclang" "nasm")
    #!/bin/sh
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} prove "$0" "$@"; done
    usage() {
        echo 'usage: just prove kani|miri|mutants [ARGS...]' >&2
        exit 2
    }
    action=${1-}
    [ -n "$action" ] || usage
    shift
    case "$action" in
    kani|miri)
        [ "$#" -eq 0 ] || usage
        step=kani.classification
        [ "$action" = kani ] || step=soundness.miri
        for tier in {{cross-tiers}}; do set -- "$@" --skip-tier "$tier"; done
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
