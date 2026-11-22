# Build the API site with build (default), or build and serve it locally with serve.
[group("build")]
docs *args:
    #!/bin/sh
    set -eu
    action=${1-build}
    [ "$#" -le 1 ] || { echo 'usage: just docs [build|serve]' >&2; exit 2; }
    case "$action" in build|serve) ;; *) echo 'usage: just docs [build|serve]' >&2; exit 2 ;; esac
    cargo run --quiet -p acacia-dev-docs --locked
    if [ "$action" = serve ]; then exec mdbook serve docs; fi
