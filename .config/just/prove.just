# Run kani and miri as verifier steps; mutants accepts diff, render and sweep scopes.
[group("quality")]
prove +args:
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
    kani)
        [ "$#" -eq 0 ] || usage
        exec just check {{host-tiers}} --skip-tier web --skip-tier no-std --skip-tier ios --skip-tier android --step kani.classification
        ;;
    miri)
        [ "$#" -eq 0 ] || usage
        exec just check {{host-tiers}} --skip-tier web --skip-tier no-std --skip-tier ios --skip-tier android --step soundness.miri
        ;;
    mutants) exec cargo run --quiet -p acacia-dev-check --locked -- mutants "$@" ;;
    *) usage ;;
    esac
