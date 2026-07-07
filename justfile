default:
    @just --list

actions *args:
    @cargo run --quiet -p acacia-dev -- actions {{args}}

actions-json:
    @cargo run --quiet -p acacia-dev -- actions --json

actions-coverage:
    @cargo run --quiet -p acacia-dev -- actions --coverage

verify tier="fast" *args:
    @cargo run --quiet -p acacia-dev -- verify "{{tier}}" {{args}}

ci tier="fast" *args:
    @cargo run --quiet -p acacia-dev -- verify "{{tier}}" {{args}}

test tier="fast" *args:
    @cargo run --quiet -p acacia-dev -- verify "{{tier}}" {{args}}

build-profile profile="full" *args:
    @cargo run --quiet -p acacia-dev -- build-bundle --engine-profile "{{profile}}" {{args}}

build-profile-fedora profile="full" *args:
    @just build-profile "{{profile}}" --target-platform fedora {{args}}

build-profile-steamos profile="full" *args:
    @just build-profile "{{profile}}" --target-platform steamos {{args}}

build-profile-ubuntu profile="full" *args:
    @just build-profile "{{profile}}" --target-platform ubuntu {{args}}

build-profile-macos profile="full" *args:
    @just build-profile "{{profile}}" --target-platform macos {{args}}

build-profile-clean profile="full" *args:
    @just build-profile "{{profile}}" --clean {{args}}

build-profile-release profile="full" *args:
    @just build-profile "{{profile}}" --release {{args}}

check-bindgen:
    @cargo run --quiet -p acacia-dev -- check-bindgen

coverage *args:
    @cargo run --quiet -p acacia-dev -- coverage {{args}}

editor-build-plan profile="full" format="json" *args:
    @cargo run --quiet -p acacia-dev -- editor-build-plan --engine-profile "{{profile}}" --format "{{format}}" {{args}}

editor-build-plan-shell profile="full" *args:
    @cargo run --quiet -p acacia-dev -- editor-build-plan --engine-profile "{{profile}}" --shell {{args}}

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
