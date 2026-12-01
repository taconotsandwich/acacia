---
name: acacia-check
description: Runs Acacia's verifier steps with `just check` and `just plan` - tiers, host gates and left-out steps, the host and cross tiers, step filters, logs, the summary line - plus the covering script, the single-crate clippy, `just lint` scopes and `just deps lockfiles`. For `just packages`, engine profiles and `just bundle`, see `acacia-packages`.
---

# Running checks

This skill says how to run each check. Which checks a change needs is the
acacia-verify skill's job (`.agents/skills/acacia-verify/SKILL.md`).

## `just check` and `just plan`

```bash
just check [<tier>...] [--skip-tier <tier>]... [--only <text>]... [--step <id>]... [--kind <kind>]...
           [--env <name>=<value>]... [--keep-going] [--jobs <n>] [--log-dir <dir>] [--timeout <seconds>]
           [--profile]
just plan  [<tier>...] [--skip-tier <tier>]... [--only <text>]... [--step <id>]... [--kind <kind>]...
           [--jobs <n>] [--json]
just check tiers
```

`check` runs the steps; `plan` prints the same selection and runs nothing.
No tier selects `fast`. `just check tiers` lists every tier. A few first
words run other checks instead of steps: `just check bindgen`, `actions`,
`complexity`, `toolchain` and `external-texture`.

### Steps and tiers

A step is a recipe under `.config/just/verify/` marked with an id. Its tiers
are its `[group("<tier>")]` attributes plus the host tier of its `host=`
gate.

- Several tiers select the steps of any of them, each once.
- `--skip-tier <tier>` drops a selected step that also belongs to that tier.
- `--only <text>` keeps steps whose id contains the text. `--only
  breadth.acacia-audio-io` also keeps that crate's variant steps and any
  crate whose name starts the same way.
- `--step <id>` keeps one exact id. An id outside the catalog, or in a
  skipped tier, is an error naming it. `--step` and `--only` together keep
  the union.
- `--kind libtest|nextest|dotnet` keeps the steps of that test runner,
  after the tier and id filters.
- `--env <name>=<value>` (`check` only) sets a variable for the steps the
  tiers and filters keep, as if it were in the environment: a step's own
  env and unset still win, and the last value of a name wins. The
  producers added to them get the variables only as one JSON object in
  `ACACIA_CHECK_STEP_ENV`, so one that stages files beside the steps' test
  executables can build them as the steps do; the probes and the check
  itself don't see it.
  The check frees each build group's test executables once its steps end;
  those of a step given `--env` stay for the caller, as `just coverage`
  needs them.
- A step's producers (the steps it depends on) are added and run first,
  once. A step runs only when its producers passed.

### Host gates

Every `host=` gate of a step must hold on this machine, or the step is left
out: `plan` lists it with the hosts it needs, and `check` counts it in the
summary. A selection that leaves out every step is an error.

| Gate | Holds on |
|---|---|
| `any`, `per-host` | every host (`per-host` results depend on the host) |
| `any-dev-only-host`, `dev-only-host`, `web` | macOS on Apple silicon, Linux x86_64 (`any-dev-only-host` results do not depend on the host) |
| `no-std` | macOS, Linux |
| `net`, `ui` | Linux x86_64 |
| `macos`, `ios` | macOS |
| `macos-aarch64`, `linux`, `linux-aarch64`, `linux-x86_64`, `windows` | that platform |
| `android` | `ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID` is set |
| `android-ndk` | a dev host with the pinned NDK tools |

The root `justfile` names the two sets of tiers that the test tools use:

- `host-tiers`: `any any-dev-only-host host dev-only-host macos linux windows net ui`. Every
  step has exactly one host tier.
- `cross-tiers`: `web no-std ios android`. Their steps cross-build inside
  the step.

`just coverage` and `just prove` select `host-tiers` and always skip
`cross-tiers`, then apply the same host gates.

### Width

The run's width comes from the host profile, with the machine's ratio from
`local/check.env`. Don't set `CARGO_BUILD_JOBS`, `ACACIA_CHECK_RATIO`,
`ACACIA_CONTAINER_CPUS` or `ACACIA_CONTAINER_MEMORY`, and don't edit
`local/check.env`. `--jobs` and `--timeout` are for diagnosing one step.

### Reading a run

- One log per step: `<log dir>/<step id>.log`. Without `--log-dir`, the log
  dir is `target/acacia-dev/run-steps/<date>-<time>-<pid>`, named in the
  run's first line.
- The last line is the summary:
  `run-steps: <n> passed, <n> failed, <n> timed out, <n> unavailable, <n> not run, <n> left out for other hosts`.
- A step exits 0 to pass and 77 when it cannot run here (unavailable).
  Unavailable fails the run, except for a step marked optional.
- Without `--keep-going` the run stops at the first failed step; the rest
  count as not run.
- Exit status: 0 when no step failed the run, 1 when one did, 2 for a usage
  or catalog error, 128 plus the signal number when stopped.
- `--profile` also records the run's CPU, memory and disk use, and its
  summary names the profile folder.

## The covering script

```bash
.agents/skills/acacia-check/scripts/covering.sh            # changed since main
.agents/skills/acacia-check/scripts/covering.sh main linux # one tier
```

[scripts/covering.sh](scripts/covering.sh) maps every crate changed since
the base, including uncommitted and untracked files, to `--only <crate>`,
and adds `fast.engine-package-sync` when the `fast` or `any-dev-only-host` tier
is selected. Then:

- **On Linux** it submits one run to the shared CI from the worktree's
  files: `just ci submit --source worktree --command just check <tiers>
  --only ... --keep-going`. No tiers selects the CI's default Linux tiers.
  It prints the run's spec; the run id is its `id` field. The acacia-ci
  skill (`.agents/skills/acacia-ci/SKILL.md`) says how to follow it.
- **On macOS and Windows** it runs `just check <tiers> --only ...
  --keep-going` on the machine. No tiers selects every platform tier, and
  the host gates leave out what this machine can't run.

Changes outside `crates/` (recipes, containers, scripts) aren't mapped.
Run `just check` with `--only` or `--step` filters naming the steps of that
area instead.

## Single-crate clippy

Bare metal on every platform:

```bash
cargo clippy -p <crate> --all-targets --locked -- -D warnings
```

## Repo checks

Bare metal on every platform, never on the shared CI:

| Command | Checks |
|---|---|
| `just lint runtime\|editor\|dev\|cli [--quick]` | clippy with `-D warnings` over that scope; `--quick` skips dependencies |
| `just lint fmt` | `cargo fmt --check` |
| `just lint caps` | 1024 lines per file and 120 Unicode code points per line (trailing CR excluded) for `.rs`, `.cs`, `.slint`, `.wgsl`, `.h` and `.sh`; counts frozen in `.config/source-caps.tsv` must match exactly |
| `just deps lockfiles` | the root lock and the standalone fixture and sample workspaces' own locks |
| `just packages [sync\|managed\|plan]` | package contracts, generated sync and profile scoping: see `.agents/skills/acacia-packages/SKILL.md` |

A warning is a failure. Fix a caps red by splitting or wrapping the source;
a frozen count that shrinks must be updated too.
