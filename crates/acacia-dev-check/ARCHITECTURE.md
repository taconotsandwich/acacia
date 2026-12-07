# acacia-dev-check

The repository gate binary: source ratchets, tool pins, disposable copies
for feature coverage and mutations, no-std probes and `--profile` records.

Package: none. Zone: dev.

## Responsibilities

- Owns the checks `just check complexity`, `just check toolchain` and
  `just check external-texture` run, the environment check the step
  runner makes before it starts steps, and `just prove mutants`.
- Owns `SourceSnapshot`: git-visible sources copied per lane for feature
  coverage and mutations, isolated from callers' sources and builds.
- Builds and measures the `sample-nostd-minimal` template for the
  desktop and bare no-std hosts.

## Layout

| Module | Responsibility |
|---|---|
| `src/main.rs`, `tasks` | Dispatch: `check <complexity\|toolchain\|environment>`, `external-texture`, `feature-check`, `mutants`, `mutants-runner`, `nostd-host-probe`, `profile-run` |
| `complexity` | Per-function cyclomatic complexity over the git-visible Rust sources with `syn`; `COMPLEXITY_CEILING` and `LEGACY_OVER_CEILING` |
| `external_texture` | Refuses wgpu external texture names in code (comments and strings stripped); `UNRELATED_CRATES` exempts `acacia-ufbx` |
| `toolchain`, `src/toolchain/environment.rs` | Versions of rustc, .NET, cargo tools, just, sccache, mdbook, Kani, Miri, node and Chrome for Testing against their pins; `environment` checks only the needs it is given and prints JSON failures |
| `cargo_hack` | `feature_check`: pinned cargo-hack, a `SourceSnapshot`, the lockfile guard in `src/cargo_hack/lockfile.rs` |
| `mutants` | `cargo mutants` scopes `diff`, `package`, `render`, `sweep`; `src/mutants/gate.rs` asks `just plan` which breadth steps, or for a named-step package which own test steps, run here, plus unprobed fixture-free `nextest` feature steps; `src/mutants/features.rs` turns on the features those steps turn on from `command`, `list` or `group`; `src/mutants/host_files.rs` excludes sources this host does not compile; `src/mutants/ledger.rs` reads `.config/mutants-uncounted.tsv` and scores out its mutants; `src/mutants/samples.rs` reads the shard `.config/mutants-samples.tsv` holds a package on; `src/mutants/outcomes.rs` reads and counts cargo-mutants' report; `src/mutants/probe.rs` checks whether the run's build compiles each missed mutant's function; `src/mutants/memory.rs` caps the memory of each test process on Linux, and `src/mutants/runner.rs` runs it in a cgroup of its scope that it kills when the test or its run ends; `src/mutants/scratch.rs` pairs a run's snapshot with its build directory and links the held baseline's build folders into the copy and the worker its producers stage beside its test executables into the build's; `src/mutants/locks.rs` takes a shared flock on `<folder>.lock` of each build folder of a baseline's plan before it starts and holds them until the package ends, so run-steps' remover frees the folders only then, killed run included; each package takes its own baseline and copy |
| `nostd_host_probe` | Builds the CLI, scaffolds and builds the template, stages artifacts and writes `receipt.txt` |
| `profile_run` | Runs a recipe script while `src/profile_run/sampler.rs` samples the host; writes `samples.tsv`, `steps.tsv`, `summary.txt` and `summary.json` |

## Key types

- `SourceSnapshot`: a lane's source copy, its target directory, the
  original `Lockfile`, the engine identity captured from the caller's
  git, and the lane `FileLock` held for its whole life.
- `Scratch`: a mutation run's disposable `SourceSnapshot`, its build
  directory `target/mutants/build` and links to the held baseline's folders.
- `Gate`: each package's steps `just plan` selects for the host tiers
  (breadth, else its own libtest steps), used to admit packages, run
  their baseline and set the mutant timeout.
- `ToolchainPins`: the pins read from `rust-toolchain.toml`,
  `global.json` and `.config/nextest.toml`; the rest come from `PINS`.

## Flow

1. `feature-check cargo hack ...`: check the cargo-hack pin, claim a
   lane (`ACACIA_CHECK_JOBS`), refresh the lane's copy from
   `git ls-files`, prepare vendored native sources, capture the engine
   identity, refuse any package path outside the copy, run cargo-hack,
   then require the lockfile to be a subset of the original.
2. `mutants <scope>`: plan the host tiers' steps, probe the memory cap;
   `package` and `diff` run each package's steps and producers as its
   baseline, held, before its copy takes the snapshot lock (`render`,
   `sweep` use cargo-mutants'); then `cargo mutants --in-place` in a copy
   linking the held folders, with their environment, features and timeout,
   skipping its own baseline only when a single step the verifier baseline
   ran built the exact feature set, and stopping a package with its
   feature set if cargo-mutants' unmutated run fails.
3. `profile-run`: spawn the script, sample processes, memory, disk and
   GPU every `ACACIA_PROFILE_INTERVAL` seconds into a run folder in the
   target directory, and exit with the script's status.

## Invariants and decisions

1. Ratchets only move one way: `COMPLEXITY_CEILING` is lowered, never
   raised; each `LEGACY_OVER_CEILING` entry must match its function
   exactly, so it can only be paid down; an `UNRELATED_CRATES` entry
   whose crate stops using the name fails the gate.
2. `just check bindgen`, not the complexity gate, checks generated bindings
   (`bindings/output`, `crates/acacia-scripting-core/src/generated`).
3. A feature check may prune `Cargo.lock` (dropping dev-dependencies)
   but never change the version, source or checksum of an entry in it.
4. Each lane keeps one source path: Cargo records files read from
   outside a package by absolute path, so a fresh path per run would
   dirty those crates every time; the identity is exported so its build
   script does not rerun either. Checks and runs keep the copy in `TMPDIR`;
   a test keeps its throwaway checkout's copies under a root it owns.
5. The snapshot must live outside the caller's sources; a temporary root
   inside the checkout is refused. A mutation run builds on disk in
   `target/mutants/build`, not in `TMPDIR`, which may be memory: empty
   when the run takes its snapshot lock and removed before it releases
   it, since the copy keeps source times that can precede the last build.
6. Version probes never let rustup install a toolchain; Kani is accepted
   only with its recorded bundle set up (`kani_setup::require_setup`).
7. `REQUIRED_RUST_TARGETS` mirrors `acacia_build::TargetPlatform` without
   depending on it, held equal by `pin_formats_deserialize_expected_fields`.
8. Shards are round-robin: shard k of N runs every Nth mutant, so one
   samples the whole package. Without `--shard`, `package` runs shard 0 of
   its `mutants-samples.tsv` row. Any scope passes only when its tests catch
   every counted mutant; a timed-out one counts as caught, since a hung test
   fails its suite. The report decides, not cargo-mutants' status.
9. Only user-approved `.config/mutants-uncounted.tsv` entries leave the
   score: exact name, category (`equivalent`, `production`, `device`) and
   why. Entries run normally: missed is uncounted; caught or timeout fails
   as stale. Malformed entries, unknown packages or absent mutants fail
   before the run. No `#[mutants::skip]`.
10. Each run moves `mutants.out` aside: cargo-mutants writes no report
    for empty scopes. Empty diffs pass; an empty package or sweep fails.
11. A package is judged by its breadth steps or, having none anywhere,
    by every libtest step whose group is exactly `<package>[...]`, bare or
    with its own target folder or `CARGO_INCREMENTAL=0`. Mutated builds union
    those steps with unprobed fixture-free single-package `nextest` steps,
    reading `command`, `list` or `group`: `--no-default-features` plus
    `<package>/<feature>` for every feature they turn on; `diff` and `sweep`
    run each package on its own so cargo selects it. `--baseline skip` is
    passed only when a single step the verifier baseline ran built the
    exact same feature arguments; otherwise cargo-mutants runs its own
    unmutated baseline under `--timeout` from the verifier baseline and
    stops the package naming the feature set on failure.
12. Host exclusions compare canonical source identities, including the
    paths `cargo mutants --list --json` names, and exclude original spellings
    so `#[path]` aliases with `..` cannot escape or hide compiled files.
13. A Linux run never tests unbounded: each test process runs through
    `mutants-runner` in a delegated systemd user scope (`MemoryMax=8G`, no
    swap), a cargo runner only `cargo test` gets, not a `CARGO_*` variable
    sccache would hash; with no scope, in a cgroup with a finite
    `memory.max` and no cleanup, or not at all. Outside the process group a
    timeout signals, the runner kills its test's cgroup once the test or
    cargo exits, and refuses any cgroup but a `run-*.scope` made for it.
14. A missed function is uncounted only when the probe build never
    compiles it. One `cargo check` puts unknown attributes after its outer
    attributes and doc comments, preserving `#[cfg]`. Positions must parse
    as function headers, with visibility and qualifiers. Missing function
    spans stay counted and are printed; other errors or undecidable probes
    fail the run.

## Dependencies

- `acacia-dev-support`, `acacia-file-lock` (lane locks), `acacia-dev-fixtures`
  (the import worker's sibling name), `acacia-chrome-for-testing` (the pinned
  browser); `cargo_metadata`, `syn`, `toml_edit`; on Linux `rustix`.
- Links no engine crate (`ci_tools_do_not_link_engine_crates` in
  `acacia-dev-policy`'s `dependency_contract`): it reaches the engine
  only through `cargo`, `just` and the `acacia` CLI it builds.
- Dev-dependencies: `acacia-dev-catalog` (the feature matrix under
  test), `acacia-engine-identity` with `capture`.
- Dependents: none. Callers: the justfile, `.config/just/` `prove.just`,
  `profile`, `run-steps` and `run-steps-environment`, and the step catalog
  of `acacia-dev-catalog`.

## Testing

- `src/tests/`, a module per command; the `cargo_hack` and `mutants`
  tests build small git fixture workspaces and run real snapshots.
- `tests/integration/`: `command_help`, `environment`, `mutants` (git
  fixtures, a fake cargo, a leaking test in a real scope) and `profile_run`.
- Steps: `fast.dev-tests-check`, `fast.complexity`, `fast.external-texture`,
  `quality.toolchain-pins`, `quality.mutation-score`,
  `isolation.nostd-host-desktop-build`, `isolation.nostd-host-bare-build`.
  Every feature-coverage row runs `feature-check`. The crate is in
  `NAMED_STEP_PACKAGES`: `fast.dev-tests-check` gates it and its mutants.

## Entry points

- Binary `acacia-dev-check`: `just check complexity|toolchain`,
  `just check external-texture`, `just prove mutants` with its test runner
  `mutants-runner`, and the `--profile` flag of Just recipes (`profile-run`).
