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

build platform profile="full" *args:
    @cargo run --quiet -p acacia-dev -- build-bundle --target-platform "{{platform}}" --engine-packages "{{profile}}" {{args}}

build-editor-app platform profile="full" *args:
    @cargo run --quiet -p acacia-dev -- build-bundle --target-platform "{{platform}}" --engine-packages "{{profile}}" {{args}}

build-launcher-app platform profile="full" *args:
    @cargo run --quiet -p acacia-dev -- build-bundle --target-platform "{{platform}}" --engine-packages "{{profile}}" {{args}}

build-fedora profile="full" *args:
    @cargo run --quiet -p acacia-dev -- build-bundle --target-platform fedora --engine-packages "{{profile}}" {{args}}

build-steamos profile="full" *args:
    @cargo run --quiet -p acacia-dev -- build-bundle --target-platform steamos --engine-packages "{{profile}}" {{args}}

build-ubuntu profile="full" *args:
    @cargo run --quiet -p acacia-dev -- build-bundle --target-platform ubuntu --engine-packages "{{profile}}" {{args}}

build-macos profile="full" *args:
    @cargo run --quiet -p acacia-dev -- build-bundle --target-platform macos --engine-packages "{{profile}}" {{args}}

build-clean platform profile="full" *args:
    @cargo run --quiet -p acacia-dev -- build-bundle --clean --target-platform "{{platform}}" --engine-packages "{{profile}}" {{args}}

build-release platform profile="full" *args:
    @cargo run --quiet -p acacia-dev -- build-bundle --release --target-platform "{{platform}}" --engine-packages "{{profile}}" {{args}}

check-bindgen:
    @cargo run --quiet -p acacia-dev -- check-bindgen

coverage *args:
    @cargo run --quiet -p acacia-dev -- coverage {{args}}

editor-build-plan profile="full" format="json" *args:
    @cargo run --quiet -p acacia-dev -- editor-build-plan --engine-packages "{{profile}}" --format "{{format}}" {{args}}

editor-build-plan-shell profile="full" *args:
    @cargo run --quiet -p acacia-dev -- editor-build-plan --engine-packages "{{profile}}" --shell {{args}}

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
