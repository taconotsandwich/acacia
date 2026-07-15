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

install-profile prefix="":
    @set -eu; \
    platform="$(just _host-platform)"; \
    just _install-profile "$platform" "{{prefix}}"

uninstall-profile prefix="":
    @set -eu; \
    platform="$(just _host-platform)"; \
    just _uninstall-profile "$platform" "{{prefix}}"

_host-platform:
    @set -eu; \
    os="$(uname -s)"; \
    case "$os" in \
        Darwin) \
            echo macos; \
            ;; \
        Linux) \
            id=""; \
            like=""; \
            if [ -r /etc/os-release ]; then \
                . /etc/os-release; \
                id="${ID:-}"; \
                like="${ID_LIKE:-}"; \
            fi; \
            case " $id $like " in \
                *" steamos "*|*" holo "*) echo steamos ;; \
                *" fedora "*|*" rhel "*|*" centos "*) echo fedora ;; \
                *" ubuntu "*|*" debian "*) echo ubuntu ;; \
                *) \
                    echo "unsupported Linux distribution '$id'; expected fedora, steamos, or ubuntu" >&2; \
                    exit 1; \
                    ;; \
            esac; \
            ;; \
        *) \
            echo "unsupported host OS '$os'; expected Linux or macOS" >&2; \
            exit 1; \
            ;; \
    esac

_install-profile platform prefix:
    @set -eu; \
    platform="{{platform}}"; \
    prefix="{{prefix}}"; \
    default_prefix=false; \
    if [ -z "$prefix" ]; then prefix="$HOME/.local"; default_prefix=true; fi; \
    case "$platform" in \
        fedora|steamos|ubuntu) \
            bundle="target/dev-bundle/acacia-$platform"; \
            install_root="$prefix/share/acacia"; \
            install_dir="$install_root/acacia-$platform"; \
            bin_dir="$prefix/bin"; \
            if [ ! -d "$bundle/bin" ]; then \
                echo "missing staged bundle: $bundle"; \
                echo "run: just build-profile-$platform <profile>"; \
                exit 1; \
            fi; \
            mkdir -p "$install_root" "$bin_dir"; \
            legacy_link="$bin_dir/acacia-editor"; \
            legacy_target="$(readlink "$legacy_link" 2>/dev/null || true)"; \
            if [ "$legacy_target" = "$install_dir/bin/acacia-editor" ]; then \
                rm -f "$legacy_link"; \
            fi; \
            rm -rf "$install_dir"; \
            cp -aL "$bundle" "$install_dir"; \
            for name in acacia acacia-launcher acacia-editor-shell; do \
                if [ -e "$install_dir/bin/$name" ]; then \
                    ln -sfn "$install_dir/bin/$name" "$bin_dir/$name"; \
                fi; \
            done; \
            echo "installed $install_dir"; \
            echo "linked commands in $bin_dir"; \
            ;; \
        macos) \
            app="target/dev-app/acacia.app"; \
            install_root="$HOME/Applications"; \
            if [ "$default_prefix" = false ]; then install_root="$prefix/Applications"; fi; \
            install_dir="$install_root/Acacia.app"; \
            bin_dir="$prefix/bin"; \
            if [ ! -d "$app/Contents/MacOS" ]; then \
                echo "missing staged app: $app"; \
                echo "run: just build-profile-macos <profile>"; \
                exit 1; \
            fi; \
            mkdir -p "$install_root" "$bin_dir"; \
            rm -rf "$install_dir"; \
            cp -aL "$app" "$install_dir"; \
            ln -sfn "$install_dir/Contents/MacOS/acacia-cli" "$bin_dir/acacia"; \
            echo "installed $install_dir"; \
            echo "linked $bin_dir/acacia"; \
            ;; \
        *) \
            echo "unknown platform '$platform'; expected fedora, steamos, ubuntu, or macos"; \
            exit 1; \
            ;; \
    esac

_uninstall-profile platform prefix:
    @set -eu; \
    platform="{{platform}}"; \
    prefix="{{prefix}}"; \
    default_prefix=false; \
    if [ -z "$prefix" ]; then prefix="$HOME/.local"; default_prefix=true; fi; \
    case "$platform" in \
        fedora|steamos|ubuntu) \
            install_root="$prefix/share/acacia"; \
            install_dir="$install_root/acacia-$platform"; \
            bin_dir="$prefix/bin"; \
            for name in acacia acacia-editor acacia-launcher acacia-editor-shell; do \
                link="$bin_dir/$name"; \
                target="$(readlink "$link" 2>/dev/null || true)"; \
                if [ "$target" = "$install_dir/bin/$name" ]; then \
                    rm -f "$link"; \
                fi; \
            done; \
            rm -rf "$install_dir"; \
            rmdir "$install_root" 2>/dev/null || true; \
            echo "uninstalled $install_dir"; \
            ;; \
        macos) \
            install_root="$HOME/Applications"; \
            if [ "$default_prefix" = false ]; then install_root="$prefix/Applications"; fi; \
            install_dir="$install_root/Acacia.app"; \
            bin_dir="$prefix/bin"; \
            link="$bin_dir/acacia"; \
            target="$(readlink "$link" 2>/dev/null || true)"; \
            if [ "$target" = "$install_dir/Contents/MacOS/acacia-cli" ]; then \
                rm -f "$link"; \
            fi; \
            rm -rf "$install_dir"; \
            echo "uninstalled $install_dir"; \
            ;; \
        *) \
            echo "unknown platform '$platform'; expected fedora, steamos, ubuntu, or macos"; \
            exit 1; \
            ;; \
    esac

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
