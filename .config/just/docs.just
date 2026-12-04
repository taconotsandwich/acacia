# Build the API site with build (default), or build and serve it locally with serve.
[group("build")]
docs *args: (local-ready "dotnet" "pkgconf" "ffmpeg" "nasm")
    #!/bin/sh
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} docs "$0" "$@"; done
    . {{ quote(justfile_directory() / ".config/just/local-env") }}
    acacia_local_env {{ quote(justfile_directory()) }}
    action=${1-build}
    [ "$#" -le 1 ] || { echo 'usage: just docs [build|serve]' >&2; exit 2; }
    case "$action" in build|serve) ;; *) echo 'usage: just docs [build|serve]' >&2; exit 2 ;; esac
    cargo run --quiet -p acacia-dev-docs --features acacia-video,acacia-vfx --locked
    if [ "$action" = serve ]; then exec mdbook serve docs; fi
