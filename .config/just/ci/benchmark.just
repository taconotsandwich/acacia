# CI backend measurements use the shared benchmark registry and result store.
benchmark run *args:
    #!/usr/bin/env bash
    export ACACIA_BENCH_CI_SOURCE=$1
    shift
    just --justfile "$ACACIA_CI_RECIPES/../../../justfile" bench build ci-infrastructure
    exec just --justfile "$ACACIA_CI_RECIPES/../../../justfile" bench run ci-infrastructure "$@"

[private]
_benchmark-prepare source destination:
    @bash "$ACACIA_CI_RECIPES/benchmark-runtime" prepare "$1" "$2"

[private]
_benchmark-reserve prepared token reason:
    @bash "$ACACIA_CI_RECIPES/benchmark-runtime" reserve "$1" "$2" "$3"

[private]
_benchmark-telemetry prepared backend:
    @bash "$ACACIA_CI_RECIPES/benchmark-runtime" telemetry "$1" "$2"

[private]
_benchmark-execute prepared case token:
    @bash "$ACACIA_CI_RECIPES/benchmark-runtime" execute "$1" "$2" "$3"

[private]
_benchmark-verify-reservation prepared token:
    @bash "$ACACIA_CI_RECIPES/benchmark-runtime" verify "$1" "$2"
