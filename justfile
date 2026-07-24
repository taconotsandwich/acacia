set positional-arguments

default:
    @just --list

actions *args:
    @cargo run --quiet -p acacia-dev -- actions {{args}}

actions-json:
    @cargo run --quiet -p acacia-dev -- actions --json

actions-coverage:
    @cargo run --quiet -p acacia-dev -- actions --coverage

check *args:
    @cargo run --quiet -p acacia-dev -- check "$@"

plan *args:
    @cargo run --quiet -p acacia-dev -- plan "$@"

tiers:
    @cargo run --quiet -p acacia-dev -- tiers

inspect *args:
    @cargo run --quiet -p acacia-dev -- inspect "$@"

line-cap:
    @cargo run --quiet -p acacia-dev -- line-cap

warnings *args:
    @cargo run --quiet -p acacia-dev -- warnings {{args}}

machete *args:
    @cargo run --quiet -p acacia-dev -- machete {{args}}

deny *args:
    @cargo run --quiet -p acacia-dev -- deny {{args}}

bench *args:
    @cargo run --quiet -p acacia-dev -- bench "$@"

bench-list *args:
    @cargo run --quiet -p acacia-dev -- bench-list "$@"

bench-check:
    @cargo run --quiet -p acacia-dev -- bench-check

bundle *args:
    @cargo run --quiet -p acacia-dev -- bundle "$@"

check-bindgen:
    @cargo run --quiet -p acacia-dev -- check-bindgen

coverage *args:
    @cargo run --quiet -p acacia-dev -- coverage {{args}}

editor-build-plan profile="full" format="json" *args:
    @cargo run --quiet -p acacia-dev -- editor-build-plan --engine-profile "{{profile}}" --format "{{format}}" {{args}}

editor-build-plan-shell profile="full" *args:
    @cargo run --quiet -p acacia-dev -- editor-build-plan --engine-profile "{{profile}}" --format shell {{args}}

engine-package-report *args:
    @cargo run --quiet -p acacia-dev -- engine-package-report {{args}}

engine-package-report-json:
    @cargo run --quiet -p acacia-dev -- engine-package-report --json

engine-package-sync *args:
    @cargo run --quiet -p acacia-dev -- engine-package-sync {{args}}

engine-package-sync-check:
    @cargo run --quiet -p acacia-dev -- engine-package-sync --check

engine-package-sync-write:
    @cargo run --quiet -p acacia-dev -- engine-package-sync --write
