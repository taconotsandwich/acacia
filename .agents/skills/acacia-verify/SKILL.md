---
name: acacia-verify
description: Chooses the checks that cover a change in the Acacia repository and says when it passes - light runs (single-crate builds, lint, format, lockfiles, source caps, package contracts) and the scoped covering check, bare metal on every platform, with the shared CI only when the user asks for a CI run. Use before committing, after rebasing, and whenever asked whether a change passes.
---

# Verifying a change

Checks are scoped to what you changed and run bare metal on every
platform: light runs (the inner loop and repo checks) and the covering
check, through `just check` and `just plan`. The shared CI runs only when
the user explicitly asks for a CI run (the acacia-ci skill).

The acacia-check skill (`.agents/skills/acacia-check/SKILL.md`) says how to
run each of them and how to read the result.

## 1. Inner loop (optional, fast)

While iterating on one crate, compile and lint just that crate with the
single-crate clippy. Never on the shared CI. When compiling a composition
root (`acacia-runtime`, `acacia-editor-app`, `acacia-cli`,
`acacia-import`, `acacia-play-child`), staged bundle or managed
`Acacia.Engine`/`Acacia.Editor` assembly, scope it to the narrowest
engine profile or package selector (`.agents/skills/acacia-packages/SKILL.md`),
never `full`.

## 2. The covering check

When the change is ready, run the covering script once. It checks every
step that builds or tests a changed crate or a crate that depends on one
directly.

Changes outside the crates (recipes, containers, scripts, root files) aren't
mapped automatically; the check names each such path. Choose the steps of
that area by hand. For example, a change
under `.config/just/ci/` needs the CI's own test steps. Ask the integrator
when you can't tell which steps cover it.

Don't run unscoped tiers unless asked. They hold the cores and memory the
other agents on the machine need. Unscoped runs happen at the push gate.

## 3. What the change also needs

The covering check is always needed. Each row below applies only when the
change is of that kind; the last column names the skill that says how to
run it.

| The change | Also needs | How |
|---|---|---|
| Any source | lint of the scope you touched, and fmt | acacia-check |
| A `Cargo.toml` or lockfile | the lockfile check; a merge can leave the standalone fixture and sample locks stale | acacia-check |
| A package's crates, features, managed sources or editor profile | `just packages`, `just packages sync`, `just packages managed` and a narrow scoped profile build | acacia-packages |
| A new C# file or `#if ACACIA_ENGINE_PACKAGE_*` guard | `managed-sources.toml`, `just packages sync` and `just packages managed` | acacia-packages |
| A new or grown `.rs`, `.cs`, `.slint`, `.wgsl`, `.h` or `.sh` file | source caps | acacia-check |
| A public Rust, C# or C ABI name | the bindings check: the generated C# must match | acacia-check; acacia-api for the name |
| A `.feature` file, step definition or scenario fixture | the feature contract, then the step of the scenario's environment | acacia-acceptance |
| Any Rust source change | `just prove mutants diff`, judged by the owning crates' own tests: each missed mutant gets a test in the crate that owns the mutated code, or goes under Exceptions with why no host test can catch it and its category | acacia-prove |
| `unsafe` code in a crate Miri interprets (`PACKAGES` in `crates/acacia-dev-formal/src/miri.rs`) | miri | acacia-prove |
| Code a Kani harness proves (`#[kani::proof]`) | kani | acacia-prove |
| A hot path, or a claim that something got faster | a benchmark baseline at the base, then a compare at the change | acacia-bench |
| Tests added for coverage, or when asked for coverage | coverage and its line floor | acacia-coverage |

## Done means

- The covering check passed. Your report names the platform and the
  run-steps summary line, and the run id of each CI run the user asked for.
- Every row above that applies is clean, with zero warnings.
- For a Rust change, your report's `Mutants:` line holds the diff run's
  `==> Mutation outcomes:` line with 0 missed, or what it
  printed instead (`No mutants in the changed lines.`, `No host-runnable
  Rust source changes to test.`); each miss it could not close is under
  Exceptions.
- Nothing beyond the covering set and the rows that apply ran unless
  someone asked for it.

If anything is red, classify it with the acacia-red skill
(`.agents/skills/acacia-red/SKILL.md`) before changing code.
