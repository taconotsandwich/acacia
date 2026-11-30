---
name: acacia-verify
description: Chooses the checks that cover a change in the Acacia repository and says when it passes - light runs (single-crate builds, lint, format, lockfiles, source caps, package contracts) bare metal on every platform, and the covering check as a scoped CI run on Linux or scoped bare-metal checks on macOS and Windows. Use before committing, after rebasing, and whenever asked whether a change passes.
---

# Verifying a change

Checks are scoped to what you changed and run where the platform says:

| Platform | Light runs: inner loop and repo checks | Covering check |
|---|---|---|
| Linux | Bare metal | The shared CI, in the fixed 1:1 unit (`ACACIA_CHECK_UNIT=1`) |
| macOS, Windows | Bare metal | Bare metal, through `just check` and `just plan` |

The acacia-check skill (`.agents/skills/acacia-check/SKILL.md`) says how to
run each of them and how to read the result.

## 1. Inner loop (optional, fast)

While iterating on one crate, compile and lint just that crate with the
single-crate clippy. Never on the shared CI.

## 2. The covering check

When the change is ready, run the covering script once. It checks every
step that names a changed crate.

Changes outside `crates/` (recipes, containers, scripts) aren't mapped
automatically: choose the steps of that area by hand. For example, a change
under `.config/just/ci/` needs the CI's own test steps. Ask the integrator
when you can't tell which steps cover it.

Don't run unscoped tiers unless asked. On Linux they hold CI workers the
other agents need. Unscoped runs happen at the push gate.

## 3. Repo checks

Run these bare metal, as they apply:

- **Lint:** the lint scope you touched, and fmt.
- **Lockfiles:** after any change to a `Cargo.toml` or lockfile. A merge
  can leave the standalone fixture and sample locks stale.
- **Source caps:** when you add or grow a `.rs`, `.cs`, `.slint`, `.wgsl`,
  `.h` or `.sh` file.
- **Package contracts:** when you change a package's features or its place
  in the editor plan.

## Done means

- The covering check passed. On Linux, its CI run id is in your report; on
  macOS and Windows, the platform and the run-steps summary line are.
- Lint, fmt and the checks above that apply are clean, with zero warnings.
- Nothing beyond the covering set ran unless someone asked for it.

If anything is red, classify it with the acacia-red skill
(`.agents/skills/acacia-red/SKILL.md`) before changing code.
