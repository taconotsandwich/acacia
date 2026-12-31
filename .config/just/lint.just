# Lint runtime, editor, dev or cli at the core engine profile unless --engine-profile names one; fmt, caps, unsafe, taffy, dotnet and dotnet-naming check source policies; --quick skips dependencies.
[group("quality")]
lint *args: (local-ready "jq" "pkgconf" "ffmpeg" "libclang" "nasm")
    #!/bin/sh
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} lint "$0" "$@"; done
    . {{ quote(justfile_directory() / ".config/just/local-env") }}
    acacia_local_env {{ quote(justfile_directory()) }}
    scope=all
    quick=false
    engine_profile=
    engine_profile_given=false
    case "${1-}" in runtime|editor|dev|cli|fmt|caps|unsafe|taffy|dotnet|dotnet-naming) scope=$1; shift ;; esac
    while [ "$#" -gt 0 ]; do
        case "$1" in
        --quick) quick=true ;;
        --engine-profile)
            [ "$#" -ge 2 ] || { echo 'usage: just lint [runtime|editor|dev|cli|fmt|caps|unsafe|taffy|dotnet|dotnet-naming] [--quick] [--engine-profile <selector>]' >&2; exit 2; }
            engine_profile=$2
            engine_profile_given=true
            shift ;;
        --engine-profile=*)
            engine_profile=${1#--engine-profile=}
            engine_profile_given=true ;;
        *)
            echo 'usage: just lint [runtime|editor|dev|cli|fmt|caps|unsafe|taffy|dotnet|dotnet-naming] [--quick] [--engine-profile <selector>]' >&2
            exit 2 ;;
        esac
        shift
    done
    case "$scope" in
    fmt|caps|unsafe|taffy|dotnet|dotnet-naming)
        [ "$quick" = false ] || { echo '--quick applies to package scopes' >&2; exit 2; }
        [ "$engine_profile_given" = false ] || { echo '--engine-profile applies to package scopes' >&2; exit 2; } ;;
    esac
    if [ "$engine_profile_given" = true ]; then
        [ -n "$engine_profile" ] || { echo '--engine-profile must not be empty' >&2; exit 2; }
    fi
    if [ "$quick" = true ]; then
        set -- --no-deps
        if [ "$scope" = editor ]; then
            exec cargo clippy --no-deps -p acacia-editor -p acacia-editor-ffi -p acacia-editor-host -p acacia-editor-runtime -p acacia-editor-mcp --all-targets --locked --features acacia-editor-runtime/presentation -- -D warnings
        fi
    fi
    # The clippy runs below take the given profile, else the one a verifier
    # run exported, else the resolver's default.
    case "$scope" in
    all|runtime|editor|dev|cli)
        if [ "$engine_profile_given" = true ] || [ -z "${ACACIA_ENGINE_PROFILE-}" ]; then
            plan=$(cargo run --target host-tuple --locked --quiet -p acacia-dev-catalog -- engine-profile "$engine_profile")
            ACACIA_ENGINE_PROFILE=$(printf '%s\n' "$plan" | jq --binary -r '.enabled_csv')
            export ACACIA_ENGINE_PROFILE
            printf '%s\n' "$plan" | jq --binary -r '(.enabled | length) as $n
                | "lint: engine profile \(.label) (\(.source), \($n) package\(if $n == 1 then "" else "s" end))"' >&2
        fi ;;
    esac
    editor=false
    if [ "$scope" = all ]; then
        case "$(rustc -vV)" in *"host: aarch64-apple-darwin"*|*"host: x86_64-unknown-linux-gnu"*) editor=true ;; esac
    fi
    case "$scope" in
    fmt) exec cargo fmt --check ;;
    caps) exec {{ quote(justfile_directory() / ".config/just/source-caps") }} ;;
    unsafe) exec just _lint-unsafe ;;
    taffy) exec just _lint-taffy ;;
    dotnet) exec just _lint-dotnet ;;
    dotnet-naming) exec just _lint-dotnet-naming ;;
    all)
        just _lint-runtime "$@"
        just _lint-cli "$@"
        just _lint-dev "$@"
        if [ "$editor" = true ]; then just _lint-editor "$@"; fi ;;
    *) exec just "_lint-$scope" "$@" ;;
    esac

lint_host := os()

[private]
_lint-runtime *args:
    @cargo run --target host-tuple --locked --quiet -p acacia-dev-catalog -- with-benchmark-features cargo clippy "$@" \
        -p acacia \
        -p acacia-animation-core \
        -p acacia-animation-ffi \
        -p acacia-animation2d \
        -p acacia-animation2d-ffi \
        -p acacia-animation2d-import \
        -p acacia-animation2d-shader-aot \
        -p acacia-animation3d \
        -p acacia-animation3d-ffi \
        -p acacia-animation3d-import \
        -p acacia-api-desc \
        -p acacia-api-manifest \
        -p acacia-app \
        -p acacia-asset \
        -p acacia-audio \
        -p acacia-audio-codec \
        -p acacia-audio-import \
        -p acacia-audio-core \
        -p acacia-audio-io \
        -p acacia-audio-event-model \
        -p acacia-audio-bank \
        -p acacia-audio-midi-io \
        -p acacia-audio-mixer-control \
        -p acacia-audio-ffi \
        -p acacia-audio-device \
        -p acacia-audio-dsp \
        -p acacia-audio-effects \
        -p acacia-audio-spatial \
        -p acacia-audio-clock \
        -p acacia-audio-capture-api \
        -p acacia-audio-analysis \
        -p acacia-audio-pcm \
        -p acacia-audio-voice \
        -p acacia-audio-source-graph \
        -p acacia-audio-midi \
        -p acacia-audio-event \
        -p acacia-audio-mixer \
        -p acacia-audio-capture \
        -p acacia-audio-plugin-api \
        -p acacia-behavior \
        -p acacia-behavior-animation \
        -p acacia-behavior-ffi \
        -p acacia-benchmark-support \
        -p acacia-binary \
        -p acacia-bindgen \
        -p acacia-boot \
        -p acacia-boot-linkcheck \
        -p acacia-browser-test-support \
        -p acacia-build \
        -p acacia-chrome-for-testing \
        -p acacia-cloth \
        -p acacia-cloth-ffi \
        -p acacia-collections \
        -p acacia-collections-ffi \
        -p acacia-compute \
        -p acacia-compute-ffi \
        -p acacia-console \
        -p acacia-core \
        -p acacia-derive \
        -p acacia-dylib \
        -p acacia-ecs \
        -p acacia-events \
        -p acacia-fs \
        -p acacia-editor-manifest \
        -p acacia-editor-play \
        -p acacia-editor-protocol \
        -p acacia-editor-rs \
        -p acacia-editor-test-support \
        -p acacia-engine-identity \
        -p acacia-engine-packages \
        -p acacia-environment \
        -p acacia-environment-ffi \
        -p acacia-environment-shader-aot \
        -p acacia-fbx \
        -p acacia-ffi-abi \
        -p acacia-file-lock \
        -p acacia-gizmos \
        -p acacia-gizmos-ffi \
        -p acacia-gltf \
        -p acacia-gpu \
        -p acacia-gpu-test-support \
        -p acacia-graph \
        -p acacia-graph-import \
        -p acacia-http-server \
        -p acacia-http-server-ffi \
        -p acacia-http-server-cdylib \
        -p acacia-image \
        -p acacia-import \
        -p acacia-import-core \
        -p acacia-import-cli \
        -p acacia-import-protocol \
        -p acacia-import-spine \
        -p acacia-import-support \
        -p acacia-import-test-support \
        -p acacia-inspection \
        -p acacia-input \
        -p acacia-input-ffi \
        -p acacia-input-core \
        -p acacia-input-macros \
        -p acacia-light2d \
        -p acacia-light3d \
        -p acacia-lightbake \
        -p acacia-light2d-shader-aot \
        -p acacia-line \
        -p acacia-loader \
        -p acacia-macro-paths \
        -p acacia-material \
        -p acacia-mesh \
        -p acacia-model-import \
        -p acacia-module-files \
        -p acacia-navigation \
        -p acacia-navigation-ffi \
        -p acacia-navigation2d \
        -p acacia-navigation2d-ffi \
        -p acacia-navigation3d \
        -p acacia-navigation3d-ffi \
        -p acacia-net \
        -p acacia-net-cdylib \
        -p acacia-net-derive \
        -p acacia-net-ffi \
        -p acacia-node \
        -p acacia-obj \
        -p acacia-paths \
        -p acacia-particles2d-ffi \
        -p acacia-particles3d-ffi \
        -p acacia-persistence-ffi \
        -p acacia-physics-core \
        -p acacia-physics-integration \
        -p acacia-physics-rapier \
        -p acacia-physics2d \
        -p acacia-physics2d-ffi \
        -p acacia-physics2d-rapier \
        -p acacia-physics3d \
        -p acacia-physics3d-ffi \
        -p acacia-physics3d-rapier \
        -p acacia-pkg \
        -p acacia-post \
        -p acacia-post-shader-aot \
        -p acacia-process-supervisor \
        -p acacia-profiler \
        -p acacia-project \
        -p acacia-reflect \
        -p acacia-render \
        -p acacia-render-integration \
        -p acacia-rendering-ffi \
        -p acacia-rendering-import \
        -p acacia-rendering-script \
        -p acacia-rendering2d-script \
        -p acacia-render2d \
        -p acacia-rendering2d-ffi \
        -p acacia-rendering2d-import \
        -p acacia-light2d-ffi \
        -p acacia-render3d \
        -p acacia-rendering-shader-aot \
        -p acacia-rendering2d-shader-aot \
        -p acacia-rendering3d-shader-aot \
        -p acacia-rendering3d-ffi \
        -p acacia-rendering3d-import \
        -p acacia-rhi \
        -p acacia-rhi-ash \
        -p acacia-rhi-metal \
        -p acacia-rhi-wgpu \
        -p acacia-run \
        -p acacia-runtime \
        -p acacia-runtime-cdylib \
        -p acacia-script-cs \
        -p acacia-script-manifest \
        -p acacia-script-host \
        -p acacia-script-rs \
        -p acacia-script-time \
        -p acacia-script-rs-derive \
        -p acacia-scripting-build \
        -p acacia-download \
        -p acacia-script-fields \
        -p acacia-scripting-core \
        -p acacia-scripting-ffi \
        -p acacia-scripting-tools \
        -p acacia-shader \
        -p acacia-shader-aot \
        -p acacia-shader-groups \
        -p acacia-shader-test-support \
        -p acacia-spline \
        -p acacia-spline-ffi \
        -p acacia-storage \
        -p acacia-target-device-runner \
        -p acacia-terrain \
        -p acacia-terrain2d \
        -p acacia-terrain2d-ffi \
        -p acacia-terrain2d-shader-aot \
        -p acacia-terrain3d-ffi \
        -p acacia-terrain3d-import \
        -p acacia-terrain3d-shader-aot \
        -p acacia-test \
        -p acacia-test-derive \
        -p acacia-test-host \
        -p acacia-test-runner \
        -p acacia-tilemap \
        -p acacia-tilemap-core \
        -p acacia-tilemap2d-shader-aot \
        -p acacia-tilemap2d-ffi \
        -p acacia-tilemap2d-import \
        -p acacia-tilemap3d \
        -p acacia-tilemap3d-ffi \
        -p acacia-tilemap3d-import \
        -p acacia-tracing-test-support \
        -p acacia-tree \
        -p acacia-tween \
        -p acacia-tween-ffi \
        -p acacia-ufbx \
        -p acacia-ui \
        -p acacia-ui-mount \
        -p acacia-ui-draw \
        -p acacia-ui-input \
        -p acacia-ui-ffi \
        -p acacia-ui-api \
        -p acacia-ui-authoring \
        -p acacia-ui-compiler \
        -p acacia-ui-controls \
        -p acacia-ui-core \
        -p acacia-ui-import \
        -p acacia-ui-layout \
        -p acacia-ui-paint \
        -p acacia-ui-shader-aot \
        -p acacia-ui-style \
        -p acacia-text \
        -p acacia-validation \
        -p acacia-curve \
        -p acacia-value \
        -p acacia-vfx \
        -p acacia-vfx-shader-aot \
        -p acacia-particles2d \
        -p acacia-particles3d \
        -p acacia-video \
        -p acacia-video-ffi \
        -p acacia-video-ffmpeg \
        -p acacia-video-fixtures \
        -p acacia-video-import \
        -p acacia-video-videotoolbox \
        -p acacia-video-vulkan \
        -p acacia-vulkan-host \
        -p acacia-vulkan-video-capabilities \
        -p acacia-water \
        -p acacia-water-ffi \
        -p acacia-water-shader-aot \
        -p acacia-web-bundle-server \
        -p acacia-wgsl-minify \
        -p acacia-window \
        -p acacia-window-ffi \
        -p acacia-window-script \
        -p acacia-winit \
        -p acacia-world-hydrate \
        -p acacia-zone \
        --all-targets --locked \
        --features acacia-animation2d/render \
        --features acacia-audio-ffi/dimension-2d \
        --features acacia-audio-ffi/dimension-3d \
        --features acacia-audio/asio \
        --features acacia-audio/jack \
        --features acacia-audio/pipewire \
        --features acacia-audio/pulseaudio \
        --features acacia-behavior-animation/animation2d \
        --features acacia-behavior-animation/animation3d \
        --features acacia-behavior-animation/graph-authoring \
        --features acacia-behavior/graph-authoring \
        --features acacia-behavior/native-scripts \
        --features acacia-bindgen/ui \
        --features acacia-boot-linkcheck/bare \
        {{ if lint_host =~ "^(linux|macos)$" { "--features acacia-boot-linkcheck/desktop" } else { "" } }} \
        --features acacia-dylib/loader \
        --features acacia-environment/runtime \
        --features acacia-import/import-worker \
        --features acacia-import/import-worker-fixtures \
        --features acacia-import-cli/acacia-import-fbx \
        --features acacia-import-cli/acacia-import-gltf \
        --features acacia-import-cli/acacia-import-obj \
        --features acacia-input/action-maps \
        --features acacia-input/authoring \
        --features acacia-light2d/shader-authoring \
        --features acacia-light3d/shader-authoring \
        --features acacia-line/shader-authoring \
        --features acacia-loader/authoring \
        --features acacia-material/shader-authoring \
        --features acacia-model-import/animation \
        --features acacia-model-import/mesh \
        --features acacia-navigation2d/physics-2d \
        --features acacia-navigation3d-ffi/test-fixtures \
        --features acacia-net/insecure-skip-verify \
        --features acacia-net/native-script-replication \
        --features acacia-net-ffi/quic \
        --features acacia-node/authoring \
        --features acacia-node/dimension-2d \
        --features acacia-node/scripting \
        --features acacia-node/std \
        --features acacia-physics-integration/acacia-animation3d \
        --features acacia-physics-integration/acacia-audio \
        --features acacia-physics-integration/acacia-navigation2d \
        --features acacia-physics-integration/acacia-navigation3d \
        --features acacia-physics-integration/acacia-physics2d \
        --features acacia-physics-integration/acacia-physics3d \
        --features acacia-physics-integration/acacia-terrain2d \
        --features acacia-physics-integration/acacia-tilemap \
        --features acacia-physics-integration/acacia-tilemap3d \
        --features acacia-physics-integration/acacia-water \
        --features acacia-post/post3d \
        --features acacia-post/shader-authoring \
        --features acacia-render/shader-authoring \
        --features acacia-render-integration/acacia-animation2d \
        --features acacia-render-integration/acacia-animation3d \
        --features acacia-render-integration/acacia-cloth \
        --features acacia-render-integration/acacia-compute \
        --features acacia-render-integration/acacia-lighting2d \
        --features acacia-render-integration/acacia-particles2d \
        --features acacia-render-integration/acacia-particles3d \
        --features acacia-render-integration/acacia-post \
        --features acacia-render-integration/acacia-rendering \
        --features acacia-render-integration/acacia-rendering2d \
        --features acacia-render-integration/acacia-rendering3d \
        --features acacia-render-integration/acacia-terrain3d \
        --features acacia-render-integration/acacia-tilemap \
        --features acacia-render-integration/acacia-ui \
        --features acacia-render-integration/acacia-water \
        --features acacia-render-integration/game-frame \
        --features acacia-render-integration/gpu-timings \
        --features acacia-render2d/lighting-2d \
        --features acacia-render2d/render \
        --features acacia-render2d/shader-authoring \
        --features acacia-render3d/shader-authoring \
        --features acacia-runtime/acacia-persistence \
        --features acacia-runtime/scripting-rs \
        --features acacia-script-cs/test-harness \
        --features acacia-script-rs/plugin \
        --features acacia-script-rs/std \
        --features acacia-shader/authoring \
        --features acacia-shader/compute \
        --features acacia-shader/graph-authoring \
        --features acacia-terrain/physics-3d \
        --features acacia-terrain/render-3d \
        --features acacia-terrain/shader-authoring \
        --features acacia-terrain2d/authoring \
        --features acacia-terrain2d/shader-authoring \
        --features acacia-terrain2d-shader-aot/acacia-lighting2d \
        --features acacia-tilemap/render \
        --features acacia-tilemap/shader-authoring \
        --features acacia-tilemap2d-shader-aot/acacia-tilemap3d \
        --features acacia-tilemap3d/authoring \
        --features acacia-tween/camera-2d \
        --features acacia-tween/camera-3d \
        --features acacia-tween/dimension-3d \
        --features acacia-tween-ffi/dimension-3d \
        --features acacia-tween/profiler \
        --features acacia-ui-paint/shader-authoring \
        --features acacia-video/ui \
        --features acacia-video-fixtures/generator \
        --features acacia-vfx-shader-aot/acacia-particles2d \
        --features acacia-vfx-shader-aot/acacia-particles3d \
        --features acacia/acacia-tweening \
        -- -D warnings

[private]
_lint-editor *args:
    @cargo run --target host-tuple --locked --quiet -p acacia-dev-catalog -- with-benchmark-features cargo clippy "$@" \
        -p acacia-animation2d-editor \
        -p acacia-animation3d-editor \
        -p acacia-audio-authoring-editor \
        -p acacia-audio-workspace-editor \
        -p acacia-audio-media-editor \
        -p acacia-audio-mixer-editor \
        -p acacia-audio-monitor-editor \
        -p acacia-audio-session-editor \
        -p acacia-audio-spatial-editor \
        -p acacia-behavior-editor \
        -p acacia-editor \
        -p acacia-editor-build \
        -p acacia-editor-cdylib \
        -p acacia-editor-ffi \
        -p acacia-editor-cli \
        -p acacia-editor-client \
        -p acacia-editor-host \
        -p acacia-editor-integration \
        -p acacia-editor-mcp \
        -p acacia-editor-runtime \
        -p acacia-editor-shaders \
        -p acacia-editor-app \
        -p acacia-editor-theme \
        -p acacia-editor-ui \
        -p acacia-graph-editor \
        -p acacia-input-editor \
        -p acacia-launcher \
        -p acacia-launcher-app \
        -p acacia-launcher-ui \
        -p acacia-light2d-editor \
        -p acacia-navigation-core-editor \
        -p acacia-navigation2d-editor \
        -p acacia-navigation3d-editor \
        -p acacia-net-editor \
        -p acacia-package-editor-fixture \
        -p acacia-persistence-editor \
        -p acacia-physics2d-editor \
        -p acacia-play-child \
        -p acacia-rendering2d-editor \
        -p acacia-rendering3d-editor \
        -p acacia-rendering-editor \
        -p acacia-terrain2d-editor \
        -p acacia-terrain3d-editor \
        -p acacia-tilemap-editor \
        -p acacia-tilemap2d-editor \
        -p acacia-tilemap3d-editor \
        -p acacia-ui-editor \
        -p acacia-timeline-editor \
        -p acacia-tweening-editor \
        -p acacia-video-editor \
        -p acacia-window-editor \
        -p acacia-world-view-integration \
        -p acacia-zone-editor \
        -p acacia-environment-editor \
        --all-targets --locked \
        --features acacia-editor-runtime/native-play \
        --features acacia-animation2d-editor/runtime \
        --features acacia-animation3d-editor/runtime \
        --features acacia-animation3d-editor/host \
        --features acacia-animation3d-editor/graph \
        --features acacia-animation3d-editor/animation2d \
        --features acacia-animation3d-editor/shell \
        --features acacia-animation3d-editor/world-view \
        --features acacia-audio-session-editor/runtime \
        --features acacia-audio-session-editor/shell \
        --features acacia-audio-session-editor/tweening \
        --features acacia-behavior-editor/runtime \
        --features acacia-net-editor/host \
        --features acacia-net-editor/shell \
        --features acacia-persistence-editor/runtime \
        --features acacia-rendering2d-editor/runtime \
        --features acacia-rendering3d-editor/project-tests \
        --features acacia-rendering3d-editor/runtime \
        --features acacia-rendering3d-editor/tweening \
        --features acacia-rendering3d-editor/world-view \
        --features acacia-rendering-editor/runtime \
        --features acacia-graph-editor/host \
        --features acacia-graph-editor/shell \
        --features acacia-ui-editor/host \
        --features acacia-tilemap2d-editor/host \
        --features acacia-terrain3d-editor/host \
        --features acacia-terrain3d-editor/world-view \
        --features acacia-tilemap2d-editor/world-view \
        --features acacia-tilemap3d-editor/host \
        --features acacia-tilemap3d-editor/world-view \
        --features acacia-timeline-editor/shell \
        --features acacia-tweening-editor/host \
        --features acacia-zone-editor/host \
        --features acacia-zone-editor/shell \
        --features acacia-zone-editor/runtime \
        --features acacia-editor-app/editor-package-acacia-editor \
        --features acacia-editor-app/editor-package-acacia-rendering2d \
        --features acacia-editor-app/editor-package-acacia-rendering3d \
        --features acacia-editor-app/editor-package-acacia-ui \
        --features acacia-editor-app/audio-editor-tests \
        --features acacia-editor-app/audio-editor-graph-tests \
        --features acacia-editor-app/editor-package-acacia-timeline \
        --features acacia-editor/import-worker-fixtures \
        --features acacia-editor-integration/package-parity \
        --features acacia-editor-integration/project-tests \
        --features acacia-editor-integration/inspection-test-support \
        --features acacia-editor-integration/import-worker-fixtures \
        --features acacia-editor-integration/editor-shell \
        --features acacia-editor-integration/acacia-animation2d \
        --features acacia-editor-integration/acacia-animation3d \
        --features acacia-editor-integration/acacia-audio \
        --features acacia-editor-integration/acacia-behavior \
        --features acacia-editor-integration/acacia-editor \
        --features acacia-editor-integration/acacia-environment3d \
        --features acacia-editor-integration/acacia-graph \
        --features acacia-editor-integration/acacia-input \
        --features acacia-editor-integration/acacia-persistence \
        --features acacia-editor-integration/acacia-physics2d \
        --features acacia-editor-integration/acacia-physics3d \
        --features acacia-editor-integration/acacia-rendering \
        --features acacia-editor-integration/acacia-rendering2d \
        --features acacia-editor-integration/acacia-rendering3d \
        --features acacia-editor-integration/acacia-terrain2d \
        --features acacia-editor-integration/acacia-tilemap \
        --features acacia-editor-integration/acacia-tilemap3d \
        --features acacia-editor-integration/acacia-timeline \
        --features acacia-editor-integration/acacia-tweening \
        --features acacia-editor-integration/acacia-ui \
        --features acacia-editor-integration/acacia-video \
        --features acacia-editor-integration/acacia-water \
        --features acacia-editor-integration/acacia-window \
        --features acacia-play-child/benchmarks \
        --features acacia-play-child/play-backend \
        --features acacia-world-view-integration/acacia-rendering \
        --features acacia-world-view-integration/acacia-rendering2d \
        --features acacia-world-view-integration/acacia-rendering3d \
        --features acacia-world-view-integration/acacia-post \
        --features acacia-world-view-integration/acacia-environment3d \
        --features acacia-world-view-integration/acacia-ui \
        --features acacia-world-view-integration/acacia-animation3d \
        --features acacia-world-view-integration/acacia-navigation3d \
        --features acacia-world-view-integration/acacia-terrain2d \
        --features acacia-world-view-integration/acacia-terrain3d \
        --features acacia-world-view-integration/acacia-tilemap \
        --features acacia-world-view-integration/acacia-tilemap3d \
        -- -D warnings

[private]
_lint-dev *args:
    @cargo clippy --locked "$@" -p acacia-bench -p acacia-dev-catalog -p acacia-dev-check -p acacia-dev-docs -p acacia-dev-fixtures -p acacia-dev-formal -p acacia-dev-inspect -p acacia-dev-packages -p acacia-dev-policy -p acacia-dev-probe -p acacia-dev-support -p acacia-ltc-table -p acacia-native-libs -p acacia-dev-bundle --all-targets --features acacia-bench/cli --features acacia-dev-fixtures/benchmarks -- -D warnings

[private]
_lint-cli *args:
    @cargo run --target host-tuple --locked --quiet -p acacia-dev-catalog -- with-benchmark-features cargo clippy "$@" \
        -p acacia-cli \
        --all-targets --locked \
        --features acacia-cli/acacia-rendering \
        -- -D warnings

[private]
_lint-unsafe:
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
    done < <(cargo metadata --no-deps --format-version 1 --locked | jq --binary -r '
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
    for package in acacia-ecs acacia-script-host acacia-script-rs; do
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

[private]
_lint-taffy:
    #!/bin/bash
    set -euo pipefail
    features=$(cargo tree --locked --workspace --all-features --target all -e features -i taffy)
    if grep -F 'taffy feature "calc"' <<<"$features" >&2; then
        echo "lint taffy: the lines above enable taffy's calc feature, which LayoutTree's Send and Sync impls rule out" >&2
        exit 1
    fi
    echo "taffy calc: off for every workspace crate, feature and target"

[private]
_lint-dotnet:
    dotnet csharpier check dotnet/

[private]
[env("MSBUILDDISABLENODEREUSE", "1")]
_lint-dotnet-naming: (local-ready "dotnet")
    #!/bin/bash
    set -euo pipefail
    . {{ quote(justfile_directory() / ".config/just/local-env") }}
    acacia_local_env {{ quote(justfile_directory()) }}
    # Naming lint checks the full managed API against the full Rust catalog;
    # never inherit a package filter from the caller's environment.
    unset AcaciaEnginePackageDefines
    out_root="{{ justfile_directory() }}/target/acacia-dev/dotnet-lint"
    # Build dependencies before linting their consumers so errors in a generator
    # or the engine cannot hide diagnostics in downstream assemblies.
    dotnet build dotnet/Acacia/Engine/Acacia.Engine.csproj -nologo \
        -p:AcaciaEditor=true -p:AcaciaDotnetOutputRoot="$out_root"
    projects=(
        Editor Testing PackageContract Engine Weaver SourceGenerator
    )
    status=0
    for name in "${projects[@]}"; do
        project="dotnet/Acacia/$name/Acacia.$name.csproj"
        echo "==> lint dotnet-naming: $project"
        dotnet build "$project" --no-incremental --no-dependencies -nologo \
            -p:AcaciaEditor=true -p:AcaciaNamingLint=true \
            -p:AcaciaDotnetOutputRoot="$out_root" || status=1
    done
    exit "$status"
