set positional-arguments

# Fetch commit-verified stable C++ Git tags into the ignored root vendor/.
vendor *args:
    @cmake "$@" -P {{ quote(justfile_directory() / ".config/vendor/sources.cmake") }}

# Fetch the vendored sources only when they are missing or no longer match their pins.
[private]
vendor-ready:
    #!/bin/sh
    sources={{ quote(justfile_directory() / ".config/vendor/sources.cmake") }}
    cmake -DACACIA_VENDOR_CHECK_ONLY=ON -P "$sources" >/dev/null 2>&1 || exec cmake -P "$sources"

import ".config/just/maintenance.just"
import ".config/just/lint.just"
import ".config/just/coverage.just"

# The verifier steps, run by tier through `just check` and `just plan`.
mod verify ".config/just/verify/mod.just"

# Capability probes the verifier steps name.
mod probe ".config/just/probe.just"

# Local CI services, isolated workers, retained results and disposable staging.
mod ci ".config/just/ci/mod.just"

# Show tasks and their default arguments.
[private]
default:
    @just --list
    @printf '\nRecipe details: just --show <task>\n'

# Run fast checks; optionally select tiers (usually dev-only-host host macos linux web no-std) or a check.
check *args: vendor-ready
    #!/usr/bin/env bash
    set -eu
    case "${1-}" in
    actions) exec cargo run --quiet -p acacia-dev-formal -- "$@" ;;
    complexity | toolchain)
        exec cargo run --quiet -p acacia-dev-check -- check "$@" ;;
    bindgen) shift; exec cargo run --quiet -p acacia-bindgen -- --check "$@" ;;
    line-cap) shift; exec {{ quote(justfile_directory() / ".config/just/line-cap") }} "$@" ;;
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

# Preview fast checks; optionally select tiers (usually dev-only-host host macos linux web no-std) and filters.
plan *args:
    #!/usr/bin/env bash
    set -eu
    case "${1-}" in
    "" | -*) set -- fast "$@" ;;
    esac
    . {{ quote(justfile_directory() / ".config/just/host-profile") }} {{ quote(justfile_directory()) }}
    exec {{ quote(justfile_directory() / ".config/just/run-steps") }} {{ quote(justfile()) }} plan "$@"

# Inspect all canonical samples; optionally select one sample.
inspect *args:
    @cargo run --quiet -p acacia-dev-inspect -- "$@"

external-texture:
    @cargo run --quiet -p acacia-dev-check -- external-texture

# Fit the LTC table the PBR shaders shade rect and disc lights with.
ltc-table:
    @cargo run --quiet -p acacia-ltc-table

# Build the engine API site in docs/_site, one page per public C# type and Rust item.
docs:
    @cargo run --quiet -p acacia-dev-docs

# Build the engine API site and serve it locally.
docs-serve: docs
    mdbook serve docs

kani *args:
    @cargo run --quiet -p acacia-dev-formal -- kani "$@"

miri:
    @cargo run --quiet -p acacia-dev-formal -- miri

# Check that no player root reaches a copyleft licence or a copyleft native library.
copyleft:
    #!/bin/sh
    set -eu
    for root in acacia acacia-runtime acacia-runtime-cdylib; do
        cargo deny --manifest-path "crates/$root/Cargo.toml" --all-features --exclude-dev \
            --config .config/deny-player.toml check licenses bans
    done

# Run all benchmark sets; `list` shows cases, `check` validates the registry.
bench *args:
    #!/usr/bin/env bash
    set -euo pipefail
    exec env -u CARGO_BUILD_TARGET cargo run --quiet -p acacia-bench -- "$@"

# Print digests of the glyph masks the UI text atlas draws from the repo fonts; compare runs across a font crate update.
glyph-digest:
    @cargo run --quiet -p acacia-ui-text --example glyph_digest

# Build the full development bundle; install/reinstall/uninstall manage the normal app, dev manages slots.
bundle *args:
    @cargo run --quiet -p acacia-dev-bundle -- "$@"

# Check package contracts; `sync` checks generated features, `plan` prints the editor plan.
packages *args:
    @cargo run --quiet -p acacia-dev-check -- packages "$@"

# Mutation-test changes against main; `render` tests its score floor, `sweep` tests everything.
mutants *args:
    @cargo run --quiet -p acacia-dev-check -- mutants "$@"
