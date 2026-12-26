---
name: acacia-verify
description: Chooses the checks that cover a change in the Acacia repository and says when it passes - light runs (single-crate builds, lint, format, lockfiles, source caps, package contracts) and the scoped covering check, bare metal on every platform, with the shared CI only when the user asks for a CI run. Use before committing, after rebasing, and whenever asked whether a change passes.
---

# Verifying a change

The acacia-check skill (`.agents/skills/acacia-check/SKILL.md`) says how to
run each check and how to read the result.

## 1. Inner loop (optional, fast)

While iterating on one crate, compile and lint just that crate with the
single-crate clippy. Every build of something a profile scopes goes
through `core` or the comma list of the engine packages the change is in
(`.agents/skills/acacia-packages/SKILL.md`): a composition root
(`acacia-runtime`, `acacia-import`, `acacia-editor-manifest`,
`acacia-editor-cli`, `acacia-play-child`, `acacia-import-cli`,
`acacia-build`, `acacia-run`, `acacia-test-runner`, `acacia-cli`,
`acacia-editor-shaders`, `acacia-editor-app`, `acacia`, plus
`acacia-dev-bundle`'s `headed` feature), a staged bundle or the managed
`Acacia.Engine`/`Acacia.Editor` assembly. Their defaults build every
package.

## 2. The covering check

When the change is ready, run the covering script once.

`just check` and `just plan` default to the `core` engine profile, whatever
the change. Pass `--engine-profile` with the comma list of the engine
packages the change is in when it reaches past `core`; `full` belongs only
to the release install and the CI recipes that name it. Steps that
require packages outside the profile or carry `profile=full` are reported
as left out (`outside profile` or `full only`) in `plan`, `plan --json` and
the summary alongside host and producer reasons.

`--covering` also keeps the steps that build a C# project holding a
changed path: the projects under `dotnet/`, the files they link, and the
`Directory.Build.props` and `global.json` MSBuild reads into them. Choose
by hand the steps of a change that no crate or C# project holds (recipes,
containers, scripts, other root files), and of one whose C# projects no
step builds; the check names both on stderr. For example, a change under
`.config/just/ci/` needs the CI's own test steps. Ask the integrator when
you can't tell which steps cover it.

Unscoped tiers hold the cores and memory the other agents on the machine
need. Unscoped runs happen at the push gate.

## 3. What the change also needs

The covering check is always needed. Each row below applies only when the
change is of that kind; the last column names the skill that says how to
run it.

| The change | Also needs | How |
|---|---|---|
| Any source | lint of the scope you touched, and fmt | acacia-check |
| A `Cargo.toml` or lockfile | every lockfile refreshed, then the lockfile check; a merge can leave the standalone fixture and sample locks stale | acacia-check |
| A package's crates, features, managed sources or editor profile | `just packages`, `just packages sync`, `just packages managed` and a narrow scoped profile build | acacia-packages |
| A new C# file or `#if ACACIA_ENGINE_PACKAGE_*` guard | `managed-sources.toml`, `just packages sync` and `just packages managed` | acacia-packages |
| A new or grown `.rs`, `.cs`, `.slint`, `.wgsl`, `.h` or `.sh` file | source caps | acacia-check |
| A public Rust, C# or C ABI name | the bindings check: the generated C# must match; the naming checker (`just lint dotnet-naming`, `naming-policy -- check`, `naming-policy -- rust-public-api --check`) with no error on a name you touched | acacia-check; acacia-api for the name and the checker |
| The naming checker (`dotnet/Acacia/Analyzers`, `crates/acacia-dev-policy/src/naming_policy`) | the analyzer tests and `cargo test -p acacia-dev-policy` | acacia-api |
| Any Rust source change | `just prove mutants diff`; a missed mutant: `AGENTS.md` and the acacia-change skill's Tests | acacia-prove |
| `unsafe` code in a crate Miri interprets (`PACKAGES` in `crates/acacia-dev-formal/src/miri.rs`) | miri | acacia-prove |
| Code a Kani harness proves (`#[kani::proof]`) | kani | acacia-prove |
| A hot path, or a claim that something got faster | a benchmark baseline at the base, then a compare at the change | acacia-bench |
| Tests added for coverage, or when asked for coverage | coverage and its line floor | acacia-coverage |

## Done means

- The covering check passed.
- Every row above that applies is clean, with zero warnings.
- For a Rust change, your report's `Mutants:` line holds the diff run's
  `==> Mutation outcomes:` line with 0 missed, or what it
  printed instead (`No mutants in the changed lines.`, `No host-runnable
  Rust source changes to test.`). A miss no host test can catch: the
  acacia-change skill's Tests.
- Nothing beyond the covering set and the rows that apply ran unless
  someone asked for it.
