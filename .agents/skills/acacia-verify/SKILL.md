---
name: acacia-verify
description: Chooses and runs the checks that cover a change in the Acacia repository, by platform - scoped CI runs from the agent's own worktree on Linux, scoped bare-metal checks on macOS and Windows, plus lint, format, lockfiles, line cap and package contracts. Use before committing, after rebasing, and whenever asked whether a change passes.
---

# Verifying a change

Checks are scoped to what you changed and run where the platform says:

| Platform | Builds and checks run | Profile |
|---|---|---|
| Linux | Never bare metal: in `containers/fedora/run` or on the shared CI | The fixed 1:1 unit (`ACACIA_CHECK_UNIT=1`) |
| macOS, Windows | Bare metal, through `just check` and `just plan` | The host profile, with the machine's ratio from `local/check.env` |

Don't set `CARGO_BUILD_JOBS`, `ACACIA_CHECK_RATIO`, `ACACIA_CONTAINER_CPUS`
or `ACACIA_CONTAINER_MEMORY` yourself, and don't edit `local/check.env`.

## 1. Inner loop (optional, fast)

While iterating on one crate, compile and lint just that crate.

On Linux, run it in the container. Load the CI's cache settings first so
the build shares the CI's compiled crates:

```bash
eval "$(just ci cache-env)"
ACACIA_HEADLESS=1 containers/fedora/run cargo clippy -p <crate> --all-targets --locked -- -D warnings
```

`ACACIA_HEADLESS=1` skips the desktop session, which compiling doesn't
need.

On macOS and Windows, run it on the machine:

```bash
cargo clippy -p <crate> --all-targets --locked -- -D warnings
```

## 2. The covering check

Check every step that names a changed crate:

```bash
.agents/skills/acacia-verify/scripts/covering.sh            # changed since main
.agents/skills/acacia-verify/scripts/covering.sh main linux # one tier
```

[scripts/covering.sh](scripts/covering.sh) maps every crate changed since
the base, including uncommitted and untracked files, to `--only <crate>`.
Then:

- **On Linux,** it submits one run to the shared CI from your worktree's
  files: `just ci submit --source worktree --command just check <tiers>
  --only ... --keep-going`. No tiers selects the CI's default Linux tiers.
  It prints the run's spec; the run id is its `id` field. Follow it with:

  ```bash
  just ci wait <id> --follow     # stream until it ends
  just ci collect <id>           # retain the evidence
  ```

- **On macOS and Windows,** it runs `just check <tiers> --only ...
  --keep-going` on the machine. No tiers selects every platform tier;
  steps whose host gates don't hold here are left out. The `macos` tier
  runs only on a Mac, and the `windows` tier only on Windows.

Changes outside `crates/` (recipes, containers, scripts) aren't mapped
automatically. Pass `--only` filters naming the steps of that area. For
example, a change under `.config/just/ci/` needs the CI's own test steps.
Ask the integrator when you can't tell which steps cover it.

Don't run unscoped tiers unless asked. On Linux they hold CI workers the
other agents need. Unscoped runs happen at the push gate.

## 3. Repo checks

Run these the way your platform builds (in the container on Linux, on the
machine elsewhere), as they apply:

- **Lint:** `just lint <runtime|editor|dev|cli>` for the scope you touched,
  and `just lint fmt`. Clippy runs with `-D warnings`; a warning is a
  failure.
- **Lockfiles:** after any change to a `Cargo.toml` or lockfile, run
  `just deps lockfiles`. The standalone fixture and sample workspaces have
  their own locks, and a merge can leave them stale.
- **Line cap:** `just check line-cap` when you add or grow a `.rs`, `.cs`,
  `.slint`, `.wgsl`, `.h` or `.sh` file. The cap is 640 lines; split the
  file rather than raise it.
- **Package contracts:** `just packages sync` when you change a package's
  features or its place in the editor plan.

## Done means

- The covering check passed. On Linux, its CI run id is in your report; on
  macOS and Windows, the platform and the run-steps summary line are.
- Lint, fmt and the checks above that apply are clean, with zero warnings.
- Nothing beyond the covering set ran unless someone asked for it.

If anything is red, classify it with the acacia-red skill
(`.agents/skills/acacia-red/SKILL.md`) before changing code.
