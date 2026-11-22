# Generate ltc-table lighting lookup data for the PBR shaders.
[group("build")]
generate +args:
    #!/bin/sh
    set -eu
    action=$1
    shift
    case "$action" in
    ltc-table) exec cargo run --quiet -p acacia-ltc-table --locked -- "$@" ;;
    *) echo 'usage: just generate ltc-table' >&2; exit 2 ;;
    esac
