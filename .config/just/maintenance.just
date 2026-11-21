# Commands shared by direct invocation and verifier maintenance steps.
fmt:
    @cargo fmt --check

# Run the dependency policy checker; arguments go to cargo-deny.
deny *args:
    @env -u CARGO_PKG_NAME cargo deny check "$@"

# Find unused Cargo dependencies. Named paths keep the scan out of nested
# worktrees, whose manifests are not part of this checkout.
machete:
    @env -u CARGO_PKG_NAME cargo machete ./Cargo.toml crates samples

# Check that every committed Cargo.lock still matches its manifest. Cargo
# resolves each one offline from the local index under --locked, so a lock
# that would change is reported and fails the check, and none is rewritten.
lockfiles:
    #!/bin/bash
    set -uo pipefail
    status=0
    checked=0
    while IFS= read -r -d '' lock; do
        checked=$((checked + 1))
        manifest=${lock%Cargo.lock}Cargo.toml
        if output=$(cargo update --workspace --locked --offline --quiet \
            --manifest-path "$manifest" 2>&1); then
            echo "lockfile current: $lock"
        else
            echo "lockfile stale: $lock" >&2
            printf '%s\n' "$output" | sed 's/^/    /' >&2
            status=1
        fi
    done < <(git ls-files -z -- '*Cargo.lock')
    if [ "$checked" -eq 0 ]; then
        echo "lockfiles: git listed no committed Cargo.lock" >&2
        exit 1
    fi
    exit "$status"

# Report committed lockfile version moves without resolving or changing locks.
lockfile-changes base="HEAD" revision="":
    @uv run --offline --no-cache --no-project python -I {{ quote(justfile_directory() / ".config/just/lockfile-changes.py") }} {{ quote(base) }} {{ quote(revision) }}

# Keep `unsafe` out of the crates that do not need it. Every library, binary
# and proc-macro root of a workspace crate whose src/ never spells `unsafe`
# carries #![forbid(unsafe_code)], so new unsafe there has to lift the forbid
# in review. A crate that declares a linkme slice is exempt: its own
# elements expand, through the slice's local macro, to
# #[unsafe(link_section)], which the forbid rejects. acacia-ecs and
# acacia-script-rs go further: they forbid unsafe and no non-test source
# spells the keyword, not even in a comment or a string. Test sources sit in
# a `tests` folder or are named `tests.rs` or `*_tests.rs`; the crate-level
# forbid covers them.
unsafe-budget:
    #!/bin/bash
    set -euo pipefail
    status=0
    forbidding=0
    while IFS=$'\t' read -r package src root; do
        if git grep -q -w unsafe -- "$src" || git grep -q -F 'distributed_slice]' -- "$src"; then
            continue
        fi
        if grep -qxF '#![forbid(unsafe_code)]' "$root"; then
            forbidding=$((forbidding + 1))
        else
            echo "$root: $package spells \`unsafe\` nowhere in $src, so this crate root must carry #![forbid(unsafe_code)]" >&2
            status=1
        fi
    done < <(cargo metadata --no-deps --format-version 1 | jq --binary -r '
        (.workspace_root + "/") as $workspace
        | .packages[]
        | .name as $package
        | (.manifest_path | ltrimstr($workspace) | rtrimstr("Cargo.toml")) as $dir
        | .targets[]
        | select(any(.kind[]; . == "lib" or . == "rlib" or . == "dylib" or . == "cdylib"
            or . == "staticlib" or . == "proc-macro" or . == "bin"))
        | [$package, $dir + "src", (.src_path | ltrimstr($workspace))]
        | @tsv')
    echo "unsafe budget: $forbidding crate roots without \`unsafe\` forbid it"
    for package in acacia-ecs acacia-script-rs; do
        src=crates/$package/src
        if ! grep -qxF '#![forbid(unsafe_code)]' "$src/lib.rs"; then
            echo "$src/lib.rs: the crate root must carry #![forbid(unsafe_code)]" >&2
            status=1
        fi
        if git grep -n -w unsafe -- "$src/*.rs" \
            ":(exclude,glob)$src/**/tests/**" \
            ":(exclude,glob)$src/**/tests.rs" \
            ":(exclude,glob)$src/**/*_tests.rs" >&2; then
            echo "$package: the lines above spell \`unsafe\`, which the crate forbids" >&2
            status=1
        else
            echo "unsafe budget: $package forbids unsafe and spells it nowhere"
        fi
    done
    exit "$status"

# LayoutTree is Send and Sync only while taffy's `calc` feature is off: a
# calc() length is the one CompactLength that holds a real pointer (see
# crates/acacia-ui-layout/src/tree.rs). Fail if any workspace crate turns it
# on, with every feature selected, for any target.
taffy-calc-off:
    #!/bin/bash
    set -euo pipefail
    features=$(cargo tree --locked --workspace --all-features --target all -e features -i taffy)
    if grep -F 'taffy feature "calc"' <<<"$features" >&2; then
        echo "taffy-calc-off: the lines above enable taffy's calc feature, which LayoutTree's Send and Sync impls rule out" >&2
        exit 1
    fi
    echo "taffy calc: off for every workspace crate, feature and target"

# Check the Kubernetes lifecycle on the configured Linux host.
k8s:
    @containers/kubernetes/conformance

clippy-game:
    @cargo clippy --no-deps -p acacia-cli --all-targets

clippy-dev:
    @cargo clippy --no-deps -p acacia-bench -p acacia-dev-catalog -p acacia-dev-check -p acacia-dev-docs -p acacia-dev-fixtures -p acacia-dev-formal -p acacia-dev-inspect -p acacia-dev-policy -p acacia-dev-probe -p acacia-dev-support -p acacia-ltc-table --all-targets

clippy-editor:
    @cargo clippy --no-deps -p acacia-editor -p acacia-editor-host -p acacia-editor-runtime -p acacia-editor-mcp --all-targets -- -D warnings

warnings_host := os()

warnings-runtime:
    @cargo clippy \
        -p acacia \
        -p acacia-acceptance-native-script-probe \
        -p acacia-acl \
        -p acacia-animation2d \
        -p acacia-animation3d \
        -p acacia-api-desc \
        -p acacia-api-manifest \
        -p acacia-app \
        -p acacia-aseprite \
        -p acacia-asset \
        -p acacia-audio \
        -p acacia-audio-core \
        -p acacia-audio-device \
        -p acacia-audio-dsp \
        -p acacia-audio-event \
        -p acacia-audio-mixer \
        -p acacia-audio-plugin-api \
        -p acacia-behavior \
        -p acacia-benchmark-support \
        -p acacia-binary \
        -p acacia-bindgen \
        -p acacia-boot \
        -p acacia-boot-linkcheck \
        -p acacia-browser-test-support \
        -p acacia-build \
        -p acacia-chrome-for-testing \
        -p acacia-cli \
        -p acacia-cloth \
        -p acacia-collections \
        -p acacia-console \
        -p acacia-core \
        -p acacia-derive \
        -p acacia-dev-bundle \
        -p acacia-dev-support \
        -p acacia-dylib \
        -p acacia-ecs \
        -p acacia-fs \
        -p acacia-editor-manifest \
        -p acacia-editor-play \
        -p acacia-editor-protocol \
        -p acacia-editor-rs \
        -p acacia-editor-test-support \
        -p acacia-engine-identity \
        -p acacia-engine-packages \
        -p acacia-environment \
        -p acacia-fbx \
        -p acacia-ffi-abi \
        -p acacia-file-lock \
        -p acacia-gizmos \
        -p acacia-gltf \
        -p acacia-gpu \
        -p acacia-gpu-test-support \
        -p acacia-graph \
        -p acacia-graph-view \
        -p acacia-graph-view-build \
        -p acacia-graph-view-ui \
        -p acacia-http \
        -p acacia-http-cdylib \
        -p acacia-image \
        -p acacia-import \
        -p acacia-import-cli \
        -p acacia-import-protocol \
        -p acacia-import-support \
        -p acacia-import-test-support \
        -p acacia-input \
        -p acacia-input-core \
        -p acacia-input-macros \
        -p acacia-light2d \
        -p acacia-light3d \
        -p acacia-lightbake \
        -p acacia-line \
        -p acacia-loader \
        -p acacia-material \
        -p acacia-mesh \
        -p acacia-model-import \
        -p acacia-module-files \
        -p acacia-navigation-core \
        -p acacia-navigation2d \
        -p acacia-navigation3d \
        -p acacia-net \
        -p acacia-net-cdylib \
        -p acacia-net-derive \
        -p acacia-node \
        -p acacia-obj \
        -p acacia-paths \
        -p acacia-physics2d \
        -p acacia-physics2d-rapier \
        -p acacia-physics3d \
        -p acacia-physics3d-rapier \
        -p acacia-pkg \
        -p acacia-post \
        -p acacia-process-supervisor \
        -p acacia-profiler \
        -p acacia-project \
        -p acacia-reflect \
        -p acacia-render \
        -p acacia-render2d \
        -p acacia-render3d \
        -p acacia-rhi \
        -p acacia-rhi-ash \
        -p acacia-rhi-metal \
        -p acacia-rhi-wgpu \
        -p acacia-run \
        -p acacia-runtime \
        -p acacia-runtime-cdylib \
        -p acacia-script-cs \
        -p acacia-script-manifest \
        -p acacia-script-rs \
        -p acacia-script-rs-derive \
        -p acacia-scripting-build \
        -p acacia-scripting-core \
        -p acacia-scripting-ffi \
        -p acacia-shader \
        -p acacia-shader-aot \
        -p acacia-storage \
        -p acacia-target-device-runner \
        -p acacia-terrain \
        -p acacia-terrain-import \
        -p acacia-test \
        -p acacia-test-derive \
        -p acacia-test-host \
        -p acacia-test-runner \
        -p acacia-tilemap \
        -p acacia-tree \
        -p acacia-tween \
        -p acacia-ufbx \
        -p acacia-ui \
        -p acacia-ui-api \
        -p acacia-ui-authoring \
        -p acacia-ui-compiler \
        -p acacia-ui-controls \
        -p acacia-ui-core \
        -p acacia-ui-layout \
        -p acacia-ui-paint \
        -p acacia-ui-style \
        -p acacia-ui-text \
        -p acacia-validation \
        -p acacia-vfx \
        -p acacia-video \
        -p acacia-video-ffmpeg \
        -p acacia-video-fixtures \
        -p acacia-video-videotoolbox \
        -p acacia-video-vulkan \
        -p acacia-vulkan-video-capabilities \
        -p acacia-water \
        -p acacia-wgsl-minify \
        -p acacia-window \
        -p acacia-winit \
        -p acacia-world-hydrate \
        -p acacia-xatlas \
        -p acacia-zone \
        --all-targets --locked \
        --features acacia-project/benchmarks \
        --features acacia-animation3d/benchmarks \
        --features acacia-editor-play/benchmarks \
        --features acacia-script-cs/acacia-audio \
        --features acacia-script-cs/dotnet \
        --features acacia-scripting-ffi/benchmarks \
        --features acacia-audio-device/benchmarks \
        --features acacia-audio-device/test-support \
        --features acacia-audio-event/benchmarks \
        --features acacia-audio-event/flac \
        --features acacia-audio-event/test-support \
        --features acacia-audio-event/wav \
        --features acacia-audio-mixer/analysis \
        --features acacia-audio-mixer/test-support \
        --features acacia-video/benchmarks \
        --features acacia-video/counter-benchmarks \
        --features acacia-zone/dimension-2d \
        --features acacia-zone/dimension-3d \
        --features acacia-animation2d/render \
        --features acacia-audio/asio \
        --features acacia-audio/dimension-2d \
        --features acacia-audio/dimension-3d \
        --features acacia-audio/ffi \
        --features acacia-audio/jack \
        --features acacia-audio/pipewire \
        --features acacia-audio/pulseaudio \
        --features acacia-boot-linkcheck/bare \
        {{ if warnings_host =~ "^(linux|macos)$" { "--features acacia-boot-linkcheck/desktop" } else { "" } }} \
        --features acacia-cloth/ffi \
        --features acacia-dylib/loader \
        --features acacia-ecs/dimension-2d \
        --features acacia-ecs/dimension-3d \
        --features acacia-environment/ffi \
        --features acacia-import/acacia-animation3d \
        --features acacia-import/acacia-graph \
        --features acacia-import/acacia-import-fbx \
        --features acacia-import/acacia-import-gltf \
        --features acacia-import/acacia-rendering \
        --features acacia-import/acacia-rendering2d \
        --features acacia-import/import-worker \
        --features acacia-import/import-worker-fixtures \
        --features acacia-input/action-maps \
        --features acacia-input/authoring \
        --features acacia-light2d/shader-authoring \
        --features acacia-light3d/shader-authoring \
        --features acacia-line/ffi \
        --features acacia-line/shader-authoring \
        --features acacia-loader/authoring \
        --features acacia-loader/std \
        --features acacia-material/shader-authoring \
        --features acacia-model-import/animation \
        --features acacia-model-import/mesh \
        --features acacia-navigation-core/ffi \
        --features acacia-navigation-core/test-fixtures \
        --features acacia-navigation2d/ffi \
        --features acacia-net/authority \
        --features acacia-net/insecure-skip-verify \
        --features acacia-net/native-script-replication \
        --features acacia-net/replication \
        --features acacia-node/authoring \
        --features acacia-node/dimension-2d \
        --features acacia-node/script-spawn \
        --features acacia-node/scripting \
        --features acacia-node/std \
        --features acacia-physics2d/ffi \
        --features acacia-physics3d/ffi \
        --features acacia-post/post3d \
        --features acacia-post/shader-authoring \
        --features acacia-render/shader-authoring \
        --features acacia-render2d/ffi \
        --features acacia-render2d/lighting-2d \
        --features acacia-render2d/render \
        --features acacia-render2d/shader-authoring \
        --features acacia-render3d/shader-authoring \
        --features acacia-script-rs/plugin \
        --features acacia-script-rs/std \
        --features acacia-scripting-core/dimension-2d \
        --features acacia-scripting-core/dimension-3d \
        --features acacia-scripting-core/managed \
        --features acacia-shader-aot/gpu-timings \
        --features acacia-shader/authoring \
        --features acacia-shader/compute \
        --features acacia-shader/graph-authoring \
        --features acacia-terrain/authoring \
        --features acacia-terrain/ffi \
        --features acacia-terrain/physics-3d \
        --features acacia-terrain/render-3d \
        --features acacia-terrain/shader-authoring \
        --features acacia-terrain/source \
        --features acacia-terrain/terrain2d \
        --features acacia-terrain/terrain3d \
        --features acacia-test-runner/build \
        --features acacia-tilemap/ffi \
        --features acacia-tilemap/physics-2d \
        --features acacia-tilemap/physics-3d \
        --features acacia-tilemap/render \
        --features acacia-tilemap/shader-authoring \
        --features acacia-tilemap/tilemap3d \
        --features acacia-tween/dimension-3d \
        --features acacia-tween/ffi \
        --features acacia-tween/profiler \
        --features acacia-ui-paint/shader-authoring \
        --features acacia-video-fixtures/generator \
        --features acacia-water/ffi \
        --features acacia/acacia-audio \
        --features acacia/acacia-input \
        --features acacia/acacia-physics2d \
        --features acacia/acacia-physics3d \
        --features acacia/acacia-rendering3d \
        -- -D warnings

warnings-editor:
    @cargo clippy \
        -p acacia-acceptance \
        -p acacia-audio-editor \
        -p acacia-bench \
        -p acacia-dev-catalog \
        -p acacia-dev-check \
        -p acacia-dev-docs \
        -p acacia-dev-fixtures \
        -p acacia-dev-formal \
        -p acacia-dev-inspect \
        -p acacia-dev-policy \
        -p acacia-dev-probe \
        -p acacia-editor \
        -p acacia-editor-build \
        -p acacia-editor-cdylib \
        -p acacia-editor-cli \
        -p acacia-editor-host \
        -p acacia-editor-mcp \
        -p acacia-editor-runtime \
        -p acacia-editor-app \
        -p acacia-editor-theme \
        -p acacia-editor-ui \
        -p acacia-graph-editor \
        -p acacia-launcher \
        -p acacia-launcher-app \
        -p acacia-launcher-ui \
        -p acacia-ltc-table \
        -p acacia-package-editor-fixture \
        -p acacia-play-child \
        -p acacia-terrain-editor \
        -p acacia-tilemap-editor \
        -p acacia-animation-inspection \
        -p acacia-behavior-inspection \
        --all-targets --locked \
        --features acacia-editor-app/benchmarks \
        --features acacia-editor-host/benchmarks \
        --features acacia-play-child/benchmarks \
        --features acacia-audio-editor/benchmarks \
        --features acacia-audio-editor/timeline \
        --features acacia-editor-runtime/editor-package-acacia-rendering \
        --features acacia-editor-runtime/editor-package-acacia-video \
        --features acacia-editor-runtime/native-play \
        --features acacia-editor-app/editor-package-acacia-editor \
        --features acacia-editor-app/editor-package-acacia-rendering2d \
        --features acacia-editor-app/editor-package-acacia-rendering3d \
        --features acacia-editor-app/editor-package-acacia-ui \
        --features acacia-editor/editor-package-acacia-animation3d \
        --features acacia-editor/editor-package-acacia-navigation3d \
        --features acacia-editor/editor-package-acacia-rendering3d \
        --features acacia-editor/editor-package-acacia-timeline \
        --features acacia-editor/editor-package-acacia-ui \
        --features acacia-editor/import-worker-fixtures \
        --features acacia-play-child/play-backend \
        -- -D warnings

# Lint every package supported by this host.
warnings: warnings-runtime
    @case "$(rustc -vV)" in *"host: aarch64-apple-darwin"*|*"host: x86_64-unknown-linux-gnu"*) just warnings-editor ;; esac
