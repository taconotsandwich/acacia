set positional-arguments

# Fetch commit-verified stable C++ Git tags into the ignored root vendor/.
vendor *args:
    @cmake "$@" -P {{ quote(justfile_directory() / ".config/vendor/sources.cmake") }}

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

# Run fast checks; optionally select tiers (mac and linux add general and unix-desktop) or a check.
check *args:
    #!/bin/sh
    set -eu
    case "${1-}" in
    actions | complexity | toolchain)
        exec cargo run --quiet -p acacia-dev -- check "$@" ;;
    bindgen) shift; exec cargo run --quiet -p acacia-bindgen -- --check "$@" ;;
    line-cap) shift; exec {{ quote(justfile_directory() / ".config/just/line-cap") }} "$@" ;;
    tiers) shift; set -- tiers "$@" ;;
    mac | linux) platform=$1; shift; set -- check general unix-desktop "$platform" "$@" ;;
    "" | -*) set -- check fast "$@" ;;
    *) set -- check "$@" ;;
    esac
    exec {{ quote(justfile_directory() / ".config/just/run-steps") }} {{ quote(justfile()) }} "$@"

# Preview fast checks; optionally select tiers (mac and linux add general and unix-desktop) and filters.
plan *args:
    #!/bin/sh
    set -eu
    case "${1-}" in
    mac | linux) platform=$1; shift; set -- general unix-desktop "$platform" "$@" ;;
    "" | -*) set -- fast "$@" ;;
    esac
    exec {{ quote(justfile_directory() / ".config/just/run-steps") }} {{ quote(justfile()) }} plan "$@"

# Inspect all canonical samples; optionally select one sample.
inspect *args:
    @cargo run --quiet -p acacia-dev -- inspect "$@"

external-texture:
    @cargo run --quiet -p acacia-dev -- external-texture

# Fit the LTC table the PBR shaders shade rect and disc lights with.
ltc-table:
    @cargo run --quiet -p acacia-dev -- ltc-table

kani *args:
    @cargo run --quiet -p acacia-dev -- kani "$@"

miri:
    @cargo run --quiet -p acacia-dev -- miri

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
    @cargo run --quiet -p acacia-dev -- bench "$@"

# Print digests of the glyph masks the UI text atlas draws from the repo fonts; compare runs across a font crate update.
glyph-digest:
    @cargo run --quiet -p acacia-ui-text --example glyph_digest

# Build the full development bundle; install/reinstall/uninstall manage the normal app, dev manages slots.
bundle *args:
    @cargo run --quiet -p acacia-dev-bundle -- "$@"

# Check package contracts; `sync` checks generated features, `plan` prints the editor plan.
packages *args:
    @cargo run --quiet -p acacia-dev -- packages "$@"

# Mutation-test changes against main; `render` tests its score floor, `sweep` tests everything.
mutants *args:
    @cargo run --quiet -p acacia-dev -- mutants "$@"
