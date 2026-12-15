---
name: acacia-check
description: Runs Acacia's verifier steps with `just check` and `just plan` - tiers, host gates and left-out steps, the host and cross tiers, step filters, logs, the summary line - plus the covering script, the single-crate clippy, `just lint` scopes and `just deps lockfiles`. For `just packages`, engine profiles and `just bundle`, see `acacia-packages`.
---

# Running checks

This skill says how to run each check. Which checks a change needs is the
acacia-verify skill's job (`.agents/skills/acacia-verify/SKILL.md`).

## `just check` and `just plan`

```bash
just check [<tier>...] [--skip-tier <tier>]... [--only <text>]... [--step <id>]... [--covering <path>]... [--kind <kind>]...
           [--engine-profile <selector>] [--env <name>=<value>]... [--keep-going] [--jobs <n>]
           [--log-dir <dir>] [--timeout <seconds>] [--profile]
just plan  [<tier>...] [--skip-tier <tier>]... [--only <text>]... [--step <id>]... [--covering <path>]... [--kind <kind>]...
           [--engine-profile <selector>] [--jobs <n>] [--json]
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
  skipped tier, is an error naming it.
- `--covering <path>` keeps the steps that check a change to that path,
  relative to the repository root: every step whose cargo command builds or
  tests the workspace member holding it, or a member whose code depends on
  it directly. A member whose tests alone use it (a dev-dependency) is
  checked only by steps that compile its tests. A path a C# project holds
  also keeps every step that builds that project. A C# project is a
  tracked `*.csproj` no member holds; it holds its folder (the innermost
  project wins), the files its items and imports link from outside it,
  and `Directory.Build.props`, `Directory.Build.targets` and `global.json`
  at or above it. A step builds the project its `dotnet build` or `dotnet
  test` names; a cargo step with `needs=dotnet` builds every library
  (neither a test project nor an executable); a step builds what its
  producers build, and every project those reference. A path no member or
  C# project holds, or whose C# projects no step builds, is named on
  stderr.
- `--step`, `--only` and `--covering` together keep the union.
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
  needs them. A build folder goes once its last step ends, unless a process
  holds a shared lock on `<folder>.lock`: then the check prints that the
  folder is held and leaves it, and a background remover deletes it once the
  holder lets go.
- A step's producers (the steps it depends on) are added and run first,
  once. A step runs only when its producers passed.

### Engine profiles

`just check` and `just plan` scope the host crates (`acacia-editor-app`,
`acacia-editor-cli`, `acacia-play-child`, `acacia-cli`, and `acacia-import`),
their fixture producers, `just lint` and dotnet steps to an engine profile:

- `--engine-profile <selector>` selects a bundled profile (`core`,
  `editor-core`, `2d`, `3d`, `headless`, `full`), a comma list of `acacia-*`
  package ids, or a profile `.toml` path (the same selectors as
  `just packages plan`).
- With no `--engine-profile`, the profile is derived from the change to the
  minimum scope it needs: the `--covering` paths when given, or else the
  branch's changed paths against `main` (merge base plus uncommitted and
  untracked files). The derivation takes the workspace members owning those
  paths and their transitive non-optional dependents, their owning catalog
  packages, any package named by a `feature = "<id>"` or
  `feature = "editor-package-<id>"` gate in a changed file, and the
  `requires` closure. A C# path no member owns adds the packages its
  `managed-sources.toml` group requires and those its
  `ACACIA_ENGINE_PACKAGE_<ID>` guards name; an engine or editor common
  file, or an unmapped path, derives `full`. With no changed paths, or
  when asked with `--engine-profile full`, the profile is `full`.
- `just plan` prints the resolved profile, whether it was given or derived,
  and the enabled packages behind it.
- Steps at default features on a scoped host are rewritten to
  `--no-default-features --features <scoped>,<extra>`; narrow steps whose
  packages lie outside the profile are left out with reason
  `outside profile`; steps marked `profile=full` are left out with reason
  `full only` at any narrower profile. Breadth rows at default are rewritten
  the same way; feature-coverage rows stay as they are.
- `run-steps` exports the enabled id list in `ACACIA_ENGINE_PROFILE` to
  generators and steps, and sets `AcaciaEnginePackageDefines` and a
  per-profile `AcaciaDotnetOutputRoot` on dotnet steps under narrower
  profiles.

### Host gates and left-out steps

Every `host=` gate of a step must hold on this machine, and the step must
fit the active engine profile, or the step is left out: `plan`,
`plan --json` and the `check` summary list each left-out step with its
reason (`host <gate>`, `outside profile`, `full only`, or `after <producer>`
when a producer is left out). A selection that leaves out every step is an
error.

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
- `cross-tiers`: `web no-std android`. Their steps cross-build inside
  the step.

### Width

The run's width comes from the host profile, with the machine's ratio from
`local/check.env`. Set `CARGO_BUILD_JOBS`, `ACACIA_CHECK_RATIO`,
`ACACIA_CONTAINER_CPUS`, `ACACIA_CONTAINER_MEMORY` or `--jobs` only when
the user asks. `--timeout` is for diagnosing one step.

### Reading a run

- One log per step: `<log dir>/<step id>.log`. Without `--log-dir`, the log
  dir is `target/acacia-dev/run-steps/<date>-<time>-<pid>`, named in the
  run's first line.
- The last line is the summary:
  `run-steps: engine profile <label> (<given|derived>), <n> passed, <n> failed, <n> timed out, <n> unavailable, <n> not run, <n> left out (<reasons>)`.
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

[scripts/covering.sh](scripts/covering.sh) passes every path changed since
the base, including uncommitted and untracked files, as `--covering <path>`,
and adds `fast.engine-package-sync` when the `fast` or `any-dev-only-host` tier
is selected. Then it runs `just check <tiers> --covering ... --keep-going`
bare metal on the machine. No tiers selects the default Linux tiers on
Linux (`any any-dev-only-host host dev-only-host linux web no-std`) and
every platform tier on macOS and Windows, and the host gates leave out
what this machine can't run.

For the paths `--covering` names on stderr, run `just check` with
`--only` or `--step` filters naming the steps of that area instead.

## Single-crate clippy

```bash
sh -c '. ./.config/just/local-env && acacia_local_env "$PWD" && exec cargo clippy -p <crate> --all-targets --locked -- -D warnings'
```

Run it from the worktree root. The just recipes load local/'s pinned tools
(cmake, nasm, ffmpeg, pkgconf, libclang, clang) through
.config/just/local-env; a bare cargo command skips them, and crates that
build video by default then fail with nasm or C header errors. The same
wrapper applies to any bare cargo test or build outside a recipe.

A composition root whose `default` turns on every engine package is linted
at the change's engine profile instead, with `--no-default-features` and
the profile's feature list (`.agents/skills/acacia-packages/SKILL.md`,
section 2).

## Repo checks

| Command | Checks |
|---|---|
| `just lint runtime\|editor\|dev\|cli [--quick] [--engine-profile <selector>]` | clippy with `-D warnings` over that scope; `--quick` skips dependencies; `--engine-profile` (or `ACACIA_ENGINE_PROFILE`) scopes host crates |
| `just lint fmt` | `cargo fmt --check` |
| `just lint caps` | 1024 lines per file and 120 Unicode code points per line (trailing CR excluded) for `.rs`, `.cs`, `.slint`, `.wgsl`, `.h` and `.sh`; counts frozen in `.config/source-caps.tsv` must match exactly |
| `just deps lockfiles` | the root lock and the standalone fixture and sample workspaces' own locks |
| `just packages [sync\|managed\|plan]` | package contracts, generated sync and profile scoping: see `.agents/skills/acacia-packages/SKILL.md` |

Fix a caps red by splitting or wrapping the source; a frozen count that
shrinks must be updated too.
