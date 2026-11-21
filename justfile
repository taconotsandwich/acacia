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
    #!/bin/sh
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
    exec {{ quote(justfile_directory() / ".config/just/run-steps") }} {{ quote(justfile()) }} "$@"

# Preview fast checks; optionally select tiers (usually dev-only-host host macos linux web no-std) and filters.
plan *args:
    #!/bin/sh
    set -eu
    case "${1-}" in
    "" | -*) set -- fast "$@" ;;
    esac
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
    root="{{justfile_directory()}}"
    if [[ -f "$root/.config/just/host-profile" ]]; then
        source "$root/.config/just/host-profile" "$root"
    fi
    exec cargo run --quiet -p acacia-bench -- "$@"

# Measure the editor UI's frame cost under scripted input, drawn offscreen; `--project <dir>` measures another project.
perf *args:
    cargo run --release --locked -p acacia-editor-ui --example editor-perf -- "$@"

# Time the editor's orbit-to-Profiler session headless, window by window; `project` opens one read-only, `report` gets JSON lines.
ui-spikes project="" report="":
    cargo run --quiet -p acacia-dev-fixtures -- fixture import-worker
    ACACIA_IMPORT_FIXTURE_WORKER_PATH={{ quote(justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker") }} \
    ACACIA_UI_SPIKES_PROJECT={{ if project == "" { "''" } else { quote(join(invocation_directory(), project)) } }} \
    ACACIA_UI_SPIKES_REPORT={{ if report == "" { "''" } else { quote(join(invocation_directory(), report)) } }} \
    env -u CARGO_BUILD_TARGET cargo test --release -p acacia-editor-ui --test integration -- \
        --exact ui_spikes::the_orbit_to_profiler_session_times_every_window --nocapture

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
