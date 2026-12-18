set positional-arguments

import ".config/just/environment.just"

# Host tiers: every tier whose steps build for the host itself; each step has exactly one.
host-tiers := "any any-dev-only-host host dev-only-host macos linux windows net ui"
# Cross tiers: steps whose tests cross-build inside them; the test tools always skip these.
cross-tiers := "web no-std android"

# Fetch commit-verified C++ Git tags into vendor/ and pinned .NET SDK, Chrome for Testing, Node and jq into the local/ shared by worktrees; sources or tools picks one.
[group("build")]
vendor *args:
    #!/bin/sh
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} vendor "$0" "$@"; done
    cmake=$(/bin/sh {{ quote(justfile_directory() / ".config/vendor/cmake.sh") }} {{ quote(justfile_directory()) }})
    what=all
    case "${1-}" in sources | tools) what=$1; shift ;; esac
    case "$what" in all | sources) "$cmake" "$@" -P {{ quote(justfile_directory() / ".config/vendor/sources.cmake") }} ;; esac
    case "$what" in all | tools) "$cmake" "$@" -P {{ quote(justfile_directory() / ".config/vendor/tools.cmake") }} ;; esac

# Fetch the vendored sources only when they are missing or no longer match their pins.
[private]
vendor-ready:
    #!/bin/sh
    set -eu
    cmake=$(/bin/sh {{ quote(justfile_directory() / ".config/vendor/cmake.sh") }} {{ quote(justfile_directory()) }})
    sources={{ quote(justfile_directory() / ".config/vendor/sources.cmake") }}
    "$cmake" -DACACIA_VENDOR_CHECK_ONLY=ON -P "$sources" >/dev/null 2>&1 || exec "$cmake" -P "$sources"

# Fetch the named local/ tools only when they are missing or no longer match their pins.
[private]
local-ready +tools:
    #!/bin/sh
    set -eu
    # CI workers bring their own tools.
    [ "${ACACIA_CHECK_UNIT-}" != 1 ] || exit 0
    cmake=$(/bin/sh {{ quote(justfile_directory() / ".config/vendor/cmake.sh") }} {{ quote(justfile_directory()) }})
    tools=$(printf '%s;' "$@")
    set -- "-DACACIA_LOCAL_TOOLS=${tools%;}" -P {{ quote(justfile_directory() / ".config/vendor/tools.cmake") }}
    "$cmake" -DACACIA_LOCAL_CHECK_ONLY=ON "$@" >/dev/null 2>&1 || exec "$cmake" "$@"

import ".config/just/deps.just"
import ".config/just/lint.just"
import ".config/just/coverage.just"
import ".config/just/docs.just"
import ".config/just/prove.just"
import ".config/just/generate.just"

# The verifier steps, run by tier through `just check` and `just plan`.
[private]
mod verify ".config/just/verify/mod.just"

# Probe gpu-adapter-*, gpu-bindless-textures, *-av1-decoder, audio-output-device, *-device, *-gui, packed-player-host, linux-network-isolation, chrome-for-testing, qemu, oci-engine, kind and kubectl.
[group("inspect")]
mod probe ".config/just/probe.just"

# Manage CI: up, down, image, cache-env, submit, ui, resume, drain, status, logs, wait, cancel, collect, cleanup, stage, stage-resume, stage-cancel, benchmark, verify, k8s, test and help.
[group("services")]
mod ci ".config/just/ci/mod.just"

# Show tasks and their default arguments.
[private]
default:
    @just --list
    @printf '\nRecipe details: just --show <task>\n'

# Check tiers, actions, complexity, toolchain, bindgen or external-texture; defaults to fast checks at core.
[group("quality")]
check *args: vendor-ready (local-ready "dotnet" "chrome-for-testing" "node" "jq" "mold" "pkgconf" "ffmpeg" "valgrind"
    "libclang" "clang" "nasm" "qemu" "android-sdk-root" "temurin" "gradle" "android-gradle-plugin")
    #!/usr/bin/env bash
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} check "$0" "$@"; done
    . {{ quote(justfile_directory() / ".config/just/local-env") }}
    acacia_local_env {{ quote(justfile_directory()) }}
    case "${1-}" in
    actions) exec cargo run --quiet -p acacia-dev-formal --locked -- "$@" ;;
    external-texture) shift; exec cargo run --quiet -p acacia-dev-check --locked -- external-texture "$@" ;;
    complexity | toolchain)
        exec cargo run --quiet -p acacia-dev-check --locked -- check "$@" ;;
    bindgen)
        shift
        cargo run --quiet -p acacia-bindgen --features ui --locked -- --check "$@"
        exec cargo run --quiet -p acacia-editor-cli --bin acacia-editor-routes --locked -- --check ;;
    tiers) shift; set -- tiers "$@" ;;
    "" | -*) set -- check fast "$@" ;;
    *) set -- check "$@" ;;
    esac
    . {{ quote(justfile_directory() / ".config/just/host-profile") }} {{ quote(justfile_directory()) }}
    case "$(uname -s):${1-}" in
    MINGW*:check | MSYS*:check | CYGWIN*:check)
        encoded=$(jq -cnr --args '$ARGS.positional | tojson | @base64' -- {{ quote(justfile_directory() / ".config/just/run-steps") }} {{ quote(justfile()) }} "$@")
        exec powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w {{ quote(justfile_directory() / ".config/just/jobserver-windows.ps1") }})" "$CARGO_BUILD_JOBS" "$(cygpath -w "$BASH")" "$encoded"
        ;;
    esac
    exec {{ quote(justfile_directory() / ".config/just/run-steps") }} {{ quote(justfile()) }} "$@"

# Preview fast checks at core; or select tiers (any any-dev-only-host dev-only-host host macos linux web no-std).
[group("quality")]
plan *args: (local-ready "jq" "mold")
    #!/usr/bin/env bash
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} plan "$0" "$@"; done
    case "${1-}" in
    "" | -*) set -- fast "$@" ;;
    esac
    . {{ quote(justfile_directory() / ".config/just/local-env") }}
    acacia_local_env {{ quote(justfile_directory()) }}
    . {{ quote(justfile_directory() / ".config/just/host-profile") }} {{ quote(justfile_directory()) }}
    exec {{ quote(justfile_directory() / ".config/just/run-steps") }} {{ quote(justfile()) }} plan "$@"

# Inspect canonical samples or glyph-digest font masks; optionally select one sample.
[group("inspect")]
inspect *args:
    #!/bin/sh
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} inspect "$0" "$@"; done
    case "${1-}" in
    glyph-digest) shift; exec cargo run --quiet -p acacia-ui-text --example glyph_digest --locked -- "$@" ;;
    *) exec cargo run --quiet -p acacia-dev-inspect --features editor-package-acacia-rendering2d,editor-package-acacia-rendering3d --locked -- "$@" ;;
    esac

# Benchmark with list, check, build, run and compare at core; measurements use the shared registry and result store.
[group("performance")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
bench *args: (local-ready "valgrind" "libclang" "nasm")
    #!/usr/bin/env bash
    set -euo pipefail
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} bench "$0" "$@"; done
    . {{ quote(justfile_directory() / ".config/just/local-env") }}
    acacia_local_env {{ quote(justfile_directory()) }}
    exec cargo run --quiet -p acacia-bench --locked -- "$@"

# Build a development bundle, core unless one is named; install/reinstall/uninstall manage the app, dev the slots.
[group("build")]
bundle *args: vendor-ready (local-ready "pkgconf" "ffmpeg" "libclang" "nasm")
    #!/bin/sh
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} bundle "$0" "$@"; done
    . {{ quote(justfile_directory() / ".config/just/local-env") }}
    acacia_local_env {{ quote(justfile_directory()) }}
    exec cargo run --quiet -p acacia-dev-bundle --locked --features acacia-ui,scripting-rs -- "$@"

# Check package contracts; `sync` checks generated features, `plan` prints the editor plan of core unless one is named.
[group("build")]
packages *args:
    #!/bin/sh
    set -eu
    for a; do [ "$a" != --profile ] || exec {{ quote(justfile_directory() / ".config/just/profile") }} packages "$0" "$@"; done
    exec cargo run --quiet -p acacia-dev-packages --locked -- "$@"
