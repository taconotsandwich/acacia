set positional-arguments

import ".config/just/maintenance.just"

# Show tasks. Every task has a default; use `just <task> --help` for options.
[private]
default:
    @just --list
    @printf '\nAll tasks have defaults. Details: just <task> --help\n'

# Run fast checks; optionally select a tier or individual check.
check *args:
    @cargo run --quiet -p acacia-dev -- check "$@"

# Preview fast checks; optionally select a tier and filters.
plan *args:
    @cargo run --quiet -p acacia-dev -- plan "$@"

# Inspect all canonical samples; optionally select one sample.
inspect *args:
    @cargo run --quiet -p acacia-dev -- inspect "$@"

external-texture:
    @cargo run --quiet -p acacia-dev -- external-texture

# Collect Rust and C# coverage; --help lists scope and report options.
coverage *args:
    @cargo run --quiet -p acacia-dev -- coverage "$@"

miri:
    @cargo run --quiet -p acacia-dev -- miri

# Run all benchmark sets; `list` shows cases, `check` validates the registry.
bench *args:
    @cargo run --quiet -p acacia-dev -- bench "$@"

# Build the full development bundle; install/reinstall/uninstall manage the normal app, dev manages slots.
bundle *args:
    @cargo run --quiet -p acacia-dev -- bundle "$@"

# Check package contracts; `sync` checks generated features, `plan` prints the editor plan.
packages *args:
    @cargo run --quiet -p acacia-dev -- packages "$@"

# Mutation-test changes against main; `render` tests its score floor, `sweep` tests everything.
mutants *args:
    @cargo run --quiet -p acacia-dev -- mutants "$@"
