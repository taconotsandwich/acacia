# Run kani, miri or mutants formal checks; mutants accepts diff, package, render and sweep scopes.
[group("quality")]
prove +args:
    #!/bin/sh
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} prove "$0" "$@"; done
    action=$1
    shift
    case "$action" in
    kani|miri) exec cargo run --quiet -p acacia-dev-formal --locked -- "$action" "$@" ;;
    mutants) exec cargo run --quiet -p acacia-dev-check --locked -- mutants --host-tiers "{{host-tiers}}" --cross-tiers "{{cross-tiers}}" "$@" ;;
    *) echo 'usage: just prove kani|miri|mutants [ARGS...]' >&2; exit 2 ;;
    esac
