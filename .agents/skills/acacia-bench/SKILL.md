---
name: acacia-bench
description: Runs Acacia's benchmarks with just bench - the benchmarks.toml registry of sets, targets, runners, metrics and capabilities, list, check, build, run, show, functions, compare, record and gate, named baselines and the result store, reading verdicts and exit codes, and registering a new Cargo bench. Use when measuring performance, comparing against a baseline, or adding or changing a benchmark.
---

# Benchmarks

```bash
just bench <list|check|build|run|show|compare|record|gate> [<set>|<target>] [options]
just bench functions <case>
just bench --help
```

`just bench` runs `cargo run -p acacia-bench` with the local tool env. The set or target defaults to
`all`. `--profile` records the run's CPU, memory and disk use, as for
`just check` (`.agents/skills/acacia-check/SKILL.md`).
`just bench covering [<base>] [--path <path>]` lists the targets that measure a change, without running them.

## The registry

Every workload is declared in the root `benchmarks.toml`. Its schema is
`crates/acacia-bench/src/registry.rs` and `registry/{metric,cases}.rs`.

| Key | Holds |
|---|---|
| `sets` | the public set ids: `audio`, `build`, `ci-infrastructure`, `cli`, `core`, `editor`, `gpu`, `import`, `loader`, `network`, `scripting-cs`, `scripting-rs`, `terrain`, `tilemap`, `video`, `web`; two are derived: `all`, and `instructions`, every target that counts instructions |
| `targets` | one buildable workload each: `id`, `runner`, the package and bench or example, `cases`, `sets`, and optionally `capabilities`, `metric`, `case_metrics`, `bounds`, `samples`, `fixtures`, `tools` |
| `metrics` | each metric's unit, direction, noise and relative threshold: `instructions`, `nanoseconds`, `gpu-nanoseconds`, `bytes`, `count` |
| `capabilities` | what a host must have for a target to run: platforms, architectures, tools, a probe or an environment variable |
| `fixtures` | helper binaries a workload needs, such as the import worker, with the variable that carries their path |
| `manual_experiments` | Cargo benches deliberately left out of the runner, each with a rationale naming its package and bench |

Runners: `cargo-instructions` and `cargo-callgrind` (instruction counts
under Valgrind), `cargo-criterion`, `cargo-example`, `cargo-counter`,
`dotnet-callgrind` and `dotnet-example`.

## Commands

| Command | Does |
|---|---|
| `list [<set>\|<target>]` | One line per case: set, target, case, runner, capabilities; then the case count |
| `check` | Validates the whole registry, and that every Cargo bench is either a target or a manual experiment. Takes no set |
| `build [<set>\|<target>]` | Builds and caches the binaries, samples and fixtures without measuring |
| `run [<set>\|<target>]` | Builds what changed, measures, saves the latest run of that selection, and prints a `VALUE` line per case: median, min, max and repeat count |
| `show [<set>\|<target>]` | Prints the saved latest run again: its values, failures and absences. Builds and measures nothing |
| `functions <case>` | Prints the functions the instructions of a counted case are in, from its latest run; after a run with `--baseline`, first the functions that moved |
| `compare [<set>\|<target>] --baseline <name>` | Compares the latest run with a named baseline |
| `record [<set>\|<target>] --baseline <name> --reason '<text>'` | Runs, then saves the results as the baseline `<name>` |
| `gate [<set>\|<target>] --baseline <name>` | Runs, then compares: exits 0 when it judged at least one sample and found no regression. Refuses to start without the baseline |

Options:

| Option | With | Does |
|---|---|---|
| `--repeat <n>` | `run`, `record`, `gate` | Independent repeats, 1 to 30; default 5 |
| `--quiet` | `run`, `record`, `gate` | Attests that the host is reserved, which relative timing needs |
| `--baseline <name>` | `run` | Runs the baseline's retained programs beside the candidate, for paired timing |
| `--baseline <name>` | `compare`, `gate`, `record` | Required: the baseline to compare with, or to save |
| `--set-baseline --reason '<text>'` | `compare` | Saves the latest run as the baseline `<name>` |
| `--engine-profile <selector>` | `build`, `run`, `record`, `gate` | Engine package profile selector (`core`, `2d`, `3d`, comma list, or `.toml` path) for crates whose `default` enables every package; defaults to `core` |

Baseline names start with an ASCII letter or digit, then letters, digits,
`-`, `_` or single dots.

## Platform scope

A target runs only where its capabilities hold. Elsewhere `build` and `run`
print `UNAVAILABLE <target>: <reason>` and record the target as absent;
nothing else is needed to scope a run to the host.

- `linux-instructions` needs Linux and Valgrind, so instruction counts are
  Linux only. On macOS most of `core` is unavailable; `list` shows which
  targets need it.
- `gpu`, `audio-output-device` and `chrome-for-testing` are probed (`just bench`
  sets `ACACIA_GPU_TEST_ADAPTER=hardware` so `gpu` targets probe a hardware
  adapter).
- `ios-simulator`, `android-emulator` and `ci-workers` need their variable
  set (`ACACIA_BENCH_IOS_SIMULATOR`, `ACACIA_BENCH_ANDROID_SERIAL`,
  `ACACIA_BENCH_CI_SOURCE`).

## Measuring a change

1. At the base commit, in its own worktree, record a baseline:
   ```bash
   just bench record <set> --baseline <name> --reason '<host and why>'
   ```
2. At the change:
   ```bash
   just bench run <set> --baseline <name>
   just bench compare <set> --baseline <name>
   ```

Compare only accepts a run of the current source: after an edit, run again.
A baseline is a reference for one machine and environment, not a portable
score; compare on the machine that recorded it. Targets in crates whose
`default` enables every engine package build without `default` features—at
`--engine-profile <selector>` when passed, or at `core` by default. A target
whose `required-features`, closed over package dependencies, need a package
the profile lacks is `UNAVAILABLE` and names the missing packages; to
measure it, pass a comma list of `acacia-*` ids that holds them. Those
targets fingerprint their enabled engine packages, so baselines are per
profile and `compare` refuses comparing runs across profiles.

A target or set without its own baseline `<name>` is judged by the newest
baseline of that name another selection recorded for its targets, and the
command prints which file it used. One baseline of `instructions` so
serves every counted target.

Counted cases are measured side by side, one per core within the free
memory, and print a `COUNTED` line each as they end. Timed targets and
those that need a graphics card run one case at a time.

## Finding where a cost is

Instruction counts hardly vary between repeats, so one is enough to look:

```bash
just bench run <target> --repeat 1 --baseline <name>
just bench functions <case>
```

`MOVED` lines name the functions whose own instructions differ most from
the baseline's program, `FUNCTION` lines the ones holding the most. A
function is never charged for what it calls. A binary without symbol names,
such as the C library, is listed by address.

## Reading a result

`compare` prints a verdict per case, with the baseline and current medians
and the change between them.

- Exit 0: no conclusive regression.
- Exit 3: inconclusive. The samples were too noisy, a timed case ran
  without `--quiet`, or there is no baseline yet (`NO BASELINE YET`).
- Any other non-zero exit: a conclusive regression, an absolute bound
  broken (`LIMIT`), or a failed workload (`FAILED`). Bounds and failures
  fail on every host.

A conclusive regression is accepted only by saving a new baseline with
`--set-baseline` and a reason. The baseline keeps only conclusive samples;
the rest print as `ABSENT`, and a failed or over-limit target still fails
the command.

## Where results live

Outside `target/`, so a clean build keeps them:

| Host | Store |
|---|---|
| macOS | `~/Library/Application Support/Acacia/bench` |
| Linux | `$XDG_STATE_HOME/acacia/bench`, or `~/.local/state/acacia/bench` |
| Windows | `%LOCALAPPDATA%/Acacia/bench` |

`ACACIA_BENCH_HOME` overrides it with an absolute path. Each worktree has
its own namespace under `namespaces/`, holding its latest `runs/` and the
raw tool output in `raw/<run-id>/`. Named `baselines/` are shared by every
worktree in the store.

## Adding a benchmark

- A new Cargo bench needs a target in `benchmarks.toml`, or a
  `manual_experiments` entry; `just bench check` fails until it has one.
- Its cases need ids unique across the registry, and the capabilities the
  workload really needs, so other hosts report it unavailable instead of
  failing.
- `just bench check` validates the registry. The runner's own unit tests
  are the `fast.dev-tests-bench` step.
