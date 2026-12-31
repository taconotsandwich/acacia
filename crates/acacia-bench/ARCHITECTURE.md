# acacia-bench

The `just bench` tool and the schema of `benchmarks.toml`: validates the
benchmark registry, prepares and caches workload programs, measures
repeated runs and compares them against named baselines kept outside
`target`.

Package: none. Zone: dev.

## Responsibilities

- The library (`registry`) owns the registry schema (targets, sets, cases,
  metrics, capabilities, fixtures, manual experiments) and its validation
  against Cargo metadata.
- The binary owns discovery of declared cases in Rust benches and managed
  workloads, preparation, execution under each `Runner`, host quiet
  qualification, provenance, durable storage, retention and comparison.
- Never hides a measured value: a noisy host makes relative timing
  inconclusive, while absolute limits and workload failures always fail,
  and every command that judges a sample prints the values it judged.

## Layout

| Module | Responsibility |
|---|---|
| `registry` (library) | `BenchmarkRegistry`, `BenchmarkSelection`, `Capability`, `EnvironmentFormat`, `RegistryError`, `TargetValidationError`, `Runner`, `TimingSource`, `Output`; `validate_id`; `cargo` (`CargoWorkspace`, `CargoRegistryError`), `Cases` (`CasesError`), `Metric` (`MetricError`) and `MetricTable` |
| `src/bench.rs` | `execute`: the `list`, `check`, `build`, `smoke`, `run`, `show`, `functions`, `compare`, `record` and `gate` commands and help; `Failure`, why a command did not complete |
| `src/bench/registry.rs`, `src/bench/registry/source.rs`, `src/bench/registry/rust_discovery.rs`, `src/bench/registry/managed_discovery.rs` | Loading the registry for the binary and checking that every declared case exists in its source and every source case is declared |
| `src/bench/prepare.rs`, `src/bench/prepare/cache.rs`, `src/bench/prepare/profile.rs`, `src/bench/fixtures.rs`, `src/bench/capabilities.rs` | Building and caching programs, samples and fixtures; engine-profile scoping; capability probes |
| `src/bench/runner.rs`, `src/bench/runner/` | Measured repeats, timing, samples, isolated workspaces and baseline programs run beside the candidate; `counted.rs` measures counted cases side by side; `smoke.rs` starts every case once |
| `src/bench/quiet.rs`, `src/bench/metrics.rs`, `src/bench/provenance.rs` | Host quiet qualification; metric parsing; the source digest and tool environment of a run |
| `src/bench/storage.rs`, `src/bench/storage/` | Namespaces per worktree, latest runs, baselines and their promotion, retained programs, retention |
| `src/bench/functions.rs` | The instructions each function of a counted case holds, read from the Callgrind output its run keeps |
| `src/bench/command_status.rs`, `src/bench/options.rs` | The status file a CI caller asks for; command-line options |

## Key types

- `BenchmarkRegistry`: the parsed `benchmarks.toml` with Cargo metadata;
  `select` resolves a set or target id into a `BenchmarkSelection` of targets,
  capabilities and fixtures. `DERIVED_SETS` are not in the file: `all`, and
  `instructions`, the targets that count instructions.
- `Runner`: the execution adapter of a target (Criterion, Callgrind
  instructions, counters, examples, .NET workloads, project tests or a
  command), which fixes the metric categories it accepts. `TimingSource`:
  whether timing is qualified on the host or trusted from the workload.

## Flow

`check` validates the whole registry and source coverage. `build` and
`run` open the worktree's namespace, reserve it and drop prepared
manifests of removed targets; `build` prepares inputs, and `run` also
measures the requested repeats, saves the latest run and prints a `VALUE`
line per sample: median, extremes and repeat count. `show` prints the saved
latest run of the worktree again without building or measuring.
`smoke` prepares as `build` does, then starts every case of every
available target once as a measured run would, outside Valgrind. It reads,
judges and saves nothing, and fails when a target does not build, a
program does not exit with success or Criterion ran no such case, or
nothing could start.
`functions` takes a case, finds the newest latest run that measured it and
sums the Callgrind output of its first repeat per function, each charged
its own instructions and never its calls; a run made with `--baseline`
also kept the baseline program's output, and the functions that differ
most are named first. Cargo benches keep their symbol names (`[profile.bench]`
in the root manifest); a program without them is listed by address.
`compare` reads the latest current-source run against a named baseline,
ends each verdict with the reference and current medians and the change
between them and, with `--set-baseline` and a reason, promotes its
conclusive samples. A selection without its own baseline of the name uses
the newest one another selection recorded for its targets, narrowed to them,
and names the file: a baseline of `instructions` judges a run of one target.
`record` is `run` and a promotion in one command, `gate` is `run` and
`compare`: without a baseline it starts nothing and exits 77, as a step
that cannot run here, and it fails when it could judge no sample, so a
gate that passes has compared something.

## Invariants and decisions

1. Unknown fields are rejected in every registry record, and ids start
   with a lowercase letter or digit.
2. Durable state lives outside `target` (`ACACIA_BENCH_HOME` or the
   platform state directory), so cleaning a build never erases the
   reference a regression is judged against.
3. Namespaces are keyed by worktree path and attempt, so parallel worktrees and CI
   attempts never replace each other's runs; baselines and content-addressed objects are shared.
4. Promotion needs a nonempty reason, conclusive samples and a source
   digest equal to the current worktree's; editing source makes a run
   stale.
5. Quiet qualifies relative limits only: available targets always run
   and absolute bounds always apply. Inconclusive commands exit 3.
6. Retention follows published references, not age or run count.
   The recorded environment leaves out how many programs a build or check
   starts at once, which changes no built program and no count: runs
   built under different limits compare.
7. Instruction runners always build with the Callgrind shim of
   `acacia-benchmark-support`; without it every instruction measurement
   fails.
   Every `valgrind` process the runner starts has `DEBUGINFOD_URLS`
   removed, so a measurement never reaches a debuginfod server.
   A workload that runs .NET under Valgrind, a managed one or a target
   that names the tool `dotnet`, gets a fixed `DOTNET_GCRegionRange`:
   the .NET collector otherwise reserves address space by the machine's
   memory, more than Valgrind can hand out on a large machine.
   A count repeats under any load: threads take turns (`--fair-sched=yes`),
   and run names have one length, since that of its path moves a program's heap.
   Counted cases run side by side, one per core within the host's free memory
   (`counted::width`); probed-device and timed targets one case at a time.
8. Cargo targets in crates whose `CargoFeatureContext` generates a
   `default` build with `--no-default-features` and `scoped_cargo_features`
   of the `--engine-profile` packages, else those a check exports in
   `ACACIA_ENGINE_PROFILE`, else of `DEFAULT_ENGINE_PROFILE`
   (`core`) when none is passed, and record their enabled package list in
   the artifact fingerprint so `compare` rejects cross-profile baselines.
   A target whose `required-features` closure needs a package the profile
   lacks is unavailable, as on a host without its capability, and the
   reason names the package. Custom profiles use the schema owned by
   `acacia-engine-packages`.

## Dependencies

- `acacia-dev-support`, `acacia-paths` (the project's `builds` and `caches` folder names
  managed discovery skips); with `cli`, `acacia-engine-packages`, `acacia-fs`, `acacia-file-lock`,
  `sha2`, `clap` and `syn`. `cargo_metadata`, `serde`, `thiserror`, `toml`. In tests,
  `acacia-process-supervisor` (`write_executable` for the programs they run).
- Dependents: `acacia-dev-catalog` (registry only, without `cli`).

## Features

- `cli` (default): the `acacia-bench` binary and its dependencies.

## Testing

- `src/tests/`: registry, cases and metrics, options, discovery, preparation and cache,
  runner, quiet, storage and baselines, command status, Callgrind function costs.
- `tests/integration/`: command help, `--engine-profile` scoping and
  cross-profile baseline refusal, concurrent namespaces, `project-test`
  measurement collection and gating, a gate against a recorded baseline,
  a smoke run, and the `all` set against baselines with noisy timing limits and the
  values `run`, `show` and `compare` print (`command-workload.py`).
- Steps: `fast.dev-tests-bench`; no breadth step (`NAMED_STEP_PACKAGES`).
  The tier `bench` runs the tool: `bench.smoke` is `smoke all`, and
  `bench.gate-instructions` is `gate instructions` against the baseline
  `main`, optional: a machine without it counts the step as unavailable.

## Entry points

- The `acacia-bench` binary behind `just bench`: `list`, `check`, `build`, `smoke`, `run`,
  `show`, `functions`, `compare`, `record`, `gate` (`covering` goes to `acacia-dev-catalog`).
- Library: `BenchmarkRegistry::load`, `select`, `PACKAGE_NAME`,
  `registry::BENCHMARK_MANIFEST_SCHEMA`.
