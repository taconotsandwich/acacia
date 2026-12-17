# acacia-dev-check

The repository gate binary: source ratchets, tool pins, disposable copies
for feature coverage and mutations, no-std probes and `--profile` records.

Package: none. Zone: dev.

## Responsibilities

- Owns `just check complexity|toolchain|external-texture`, the step
  runner's pre-step environment check, and `just prove mutants`.
- Owns `SourceSnapshot`: git-visible sources copied per lane for feature
  coverage and mutations, isolated from callers' sources and builds.
- Builds and measures `sample-nostd-minimal` on desktop and bare no-std hosts.

## Layout

| Module | Responsibility |
|---|---|
| `src/main.rs`, `tasks` | Dispatch: `check <complexity\|toolchain\|environment>`, `external-texture`, `feature-check`, `mutants`, `mutants-runner`, `nostd-host-probe`, `profile-run` |
| `complexity` | Per-function cyclomatic complexity over the git-visible Rust sources with `syn`; `COMPLEXITY_CEILING` and `LEGACY_OVER_CEILING` |
| `external_texture` | Refuses wgpu external texture names in code (comments and strings stripped); `UNRELATED_CRATES` exempts `acacia-ufbx` |
| `toolchain`, `src/toolchain/environment.rs` | Versions of rustc, .NET, cargo tools, just, sccache, mdbook, Kani, Miri, node and Chrome for Testing against their pins; `environment` checks only the needs it is given and prints JSON failures |
| `cargo_hack` | `feature_check`: pinned cargo-hack, a `SourceSnapshot`, the lockfile guard in `src/cargo_hack/lockfile.rs` |
| `mutants` | `cargo mutants` scopes `diff`, `package`, `render`, `sweep`; `src/mutants/profile.rs` resolves the run's one engine profile, given or derived from what the scope mutates (the diff's paths, the package's files, `render`'s two files, every file for `sweep`); `src/mutants/gpu.rs` runs `just probe::gpu-adapter-any` once per run and computes per-package `PackageGpu` status and announcements; `src/mutants/gate.rs` asks `just plan` with that profile which breadth steps, or for a named-step package which own test steps, run here, plus single-package `gpu`-tier test steps from the plan on a GPU host and unprobed fixture-free `nextest` feature steps; `src/mutants/features.rs` turns on the features those steps turn on from `command`, `list` or `group`; `src/mutants/host_files.rs` excludes sources this host does not compile and refuses compiled production sources cargo-mutants never lists; `src/mutants/unlisted.rs` reads `.config/mutants-unlisted.tsv`, the sources the user lets stay unlisted, and judges both ways; `src/mutants/ledger.rs` reads `.config/mutants-uncounted.tsv` and scores out its active mutants; `src/mutants/samples.rs` reads the shard `.config/mutants-samples.tsv` holds a package on; `src/mutants/outcomes.rs` reads and counts cargo-mutants' report, writes `report.json` with per-package GPU metadata (`gpu_tests`, `gpu_status`, `gpu_adapter`, `gpu_steps`) and judges a run by it; `src/mutants/probe.rs` checks whether the run's build compiles each missed mutant's function; `src/mutants/memory.rs` caps the memory of each test process on Linux, and `src/mutants/runner.rs` runs it in a cgroup of its scope that it kills when the test or its run ends; `src/mutants/scratch.rs` pairs a run's snapshot with its build directory and links the held baseline's build folders into the copy and the worker its producers stage beside its test executables into the build's; `src/mutants/locks.rs` takes a shared flock on `<folder>.lock` of each build folder of a baseline's plan before it starts and holds them until the package ends, so run-steps' remover frees the folders only then, killed run included; each package takes its own baseline and copy |
| `nostd_host_probe` | Builds the CLI, scaffolds and builds the template, stages artifacts and writes `receipt.txt` |
| `profile_run` | Runs a recipe script while `src/profile_run/sampler.rs` samples the host; writes `samples.tsv`, `steps.tsv`, `summary.txt` and `summary.json` |

## Key types

- `SourceSnapshot`: a lane's source copy, target directory, original
  `Lockfile`, caller git-captured engine identity, and lifetime `FileLock`.
- `Scratch`: a mutation run's disposable `SourceSnapshot`, its build
  directory `target/mutants/build` and links to the held baseline's folders.
- `Gate`: each package's host-tier steps from `just plan` (breadth, else
  own libtest steps, plus single-package `gpu`-tier libtest steps from the
  plan when `GpuStatus::Available`), baselines and timeout, scoped to one
  `EngineProfile` and per-package `PackageGpu` (named on outcomes and `report.json`).
- `ToolchainPins`: pins from `rust-toolchain.toml`, `global.json` and
  `.config/nextest.toml`; the rest come from `PINS`.

## Flow

1. `feature-check cargo hack ...`: check the cargo-hack pin, claim a lane
   (`ACACIA_CHECK_JOBS`), refresh the copy from `git ls-files`, prepare
   vendored native sources, capture the engine identity, refuse package paths
   outside the copy, run cargo-hack, and require a subset lockfile.
2. `mutants <scope>`: resolve the engine profile, probe
   `probe::gpu-adapter-any`, plan host-tier steps and probe the memory cap;
   `package`/`diff` run each package's steps and producers as its held
   baseline before taking the snapshot lock (`render`/`sweep` use
   cargo-mutants'); run `cargo mutants --in-place` in a copy with the held
   folders, environment, features and timeout; refuse if scopes stop working.
3. `profile-run`: spawn the script, sample processes, memory, disk and GPU
   every `ACACIA_PROFILE_INTERVAL` seconds into a run folder in the target
   directory, and exit with the script's status.

## Invariants and decisions

1. Ratchets move one way: `COMPLEXITY_CEILING` only drops; each
   `LEGACY_OVER_CEILING` entry matches its function exactly to pay down;
   unused `UNRELATED_CRATES` entries fail the gate.
2. `just check bindgen`, not the complexity gate, checks generated bindings
   (`bindings/output`, `crates/acacia-scripting-core/src/generated`).
3. A feature check may prune `Cargo.lock` (dropping dev-dependencies)
   but never change the version, source or checksum of an entry in it.
4. Each lane keeps one source path: Cargo tracks external reads by absolute
   path, so fresh paths would dirty crates; engine identity is exported so
   its build script skips reruns. Checks use `TMPDIR`; tests use a root
   they own for throwaway checkout copies. A snapshot removes the copies
   under its root whose recorded checkout is gone, as nothing else would.
5. Snapshots live outside caller sources (roots inside the checkout fail).
   Mutation runs build on disk in `target/mutants/build`, not `TMPDIR`:
   emptied after taking the snapshot lock and removed before releasing it,
   because copy source timestamps can precede the last build.
6. Version probes never let rustup install a toolchain; Kani is accepted
   only with its recorded bundle set up (`kani_setup::require_setup`).
7. `REQUIRED_RUST_TARGETS` mirrors `acacia_build::TargetPlatform` without
   depending on it, held equal by `pin_formats_deserialize_expected_fields`.
8. Shards are round-robin (shard k of N runs every Nth mutant). Without
   `--shard`, `package` runs shard 0 of its `mutants-samples.tsv` row. Any
   scope passes only if tests catch or time out every counted mutant; the
   report decides, not cargo-mutants' exit status.
9. Only user-approved `.config/mutants-uncounted.tsv` entries (exact name,
   `equivalent`/`production`/`gpu`/`audio-device`, why) leave the score.
   Missed is uncounted and caught/timeout fails as stale, except `gpu`
   entries when a `gpu`-tier step covers the package's tests, which judge
   normally; malformed, unknown package or absent entries fail upfront. No `#[mutants::skip]`.
10. Each run moves `mutants.out` aside: cargo-mutants omits empty reports.
    Empty diffs pass; empty packages or sweeps fail. All-unviable mutants
    pass in `diff` (its gated baseline built and passed) and fail as inert
    in `package` or `sweep`.
11. Packages use breadth steps or, having none, libtest steps with group
    `<package>[...]` (bare, own target dir, or `CARGO_INCREMENTAL=0`), plus
    single-package `gpu`-tier libtest steps when `GpuStatus::Available`
    (narrowing `ACACIA_GPU_TEST_ADAPTER` from `any` to a required stricter
    policy), unioned with unprobed fixture-free single-package `nextest`
    steps. `diff`/`sweep` run per package; `--baseline skip` applies only
    when one baseline step built the exact feature set, else cargo-mutants
    runs its own baseline under `--timeout` and names the features on failure.
12. Host exclusions compare canonical identities (including `cargo mutants
    --list --json` paths) and drop original spellings so `#[path]` `..`
    aliases cannot hide files. Compiled production sources (lib, bin,
    proc-macro dep-info) must appear in `cargo mutants --list-files --json`
    (read without `mutants.toml`) or `.config/mutants-unlisted.tsv` (for
    `include!`). Unlisted entries only shrink; listed or missing ones fail
    as stale.
13. On Linux `mutants-runner` (passed as cargo runner only to `cargo test`,
    never via `CARGO_*` for sccache) bounds tests in a delegated systemd
    user scope (`MemoryMax=8G`, no swap), or a finite-`memory.max` cgroup
    with no cleanup, or not at all. Timeouts signal outside the process
    group; the runner kills only its `run-*.scope` when test or cargo exits.
14. A missed function is uncounted only if a `cargo check` probe placing an
    unknown attribute after outer attributes/docs (keeping `#[cfg]`) never
    compiles it. Positions must parse as function headers; missing spans
    stay counted and print; other errors or undecidable probes fail.
15. A mutation run resolves one engine profile before its gate plans and
    passes that `--engine-profile` to every `just plan` and `just check`. A
    step the profile leaves out is neither a baseline step nor a feature
    source: no mutant is judged by a step that did not run.

## Dependencies

- `acacia-dev-support`, `acacia-file-lock` (lane locks), `acacia-dev-fixtures`
  (import worker sibling name), `acacia-chrome-for-testing` (pinned browser),
  `acacia-dev-catalog` (engine profile resolver); `cargo_metadata`, `syn`,
  `toml_edit`; on Linux `rustix`.
- Links no engine crate (`ci_tools_do_not_link_engine_crates` in
  `acacia-dev-policy`'s `dependency_contract`): it reaches the engine
  only through `cargo`, `just` and the `acacia` CLI it builds.
- Dev-dependencies: `acacia-process-supervisor` (test scripts), `acacia-engine-identity` (`capture`).
- Dependents: none. Callers: the justfile, `.config/just/` `prove.just`, `profile`,
  `run-steps`, `run-steps-environment`, and the `acacia-dev-catalog` step catalog.

## Testing

- Unit (`src/tests/`, a module per command; `cargo_hack` and `mutants`
  build small git fixture workspaces and run real snapshots); integration
  (`tests/integration/`: `command_help`, `environment`, `mutants` (git
  fixtures, a fake cargo and just, a leaking test in a real scope), `profile_run`).
- Steps: `fast.dev-tests-check`, `fast.complexity`, `fast.external-texture`,
  `quality.toolchain-pins`, `quality.mutation-score`,
  `isolation.nostd-host-desktop-build`, `isolation.nostd-host-bare-build`;
  every feature-coverage row runs `feature-check`. `NAMED_STEP_PACKAGES`:
  `fast.dev-tests-check` gates it and its mutants.

## Entry points

- Binary `acacia-dev-check`: `just check complexity|toolchain|external-texture`,
  `just prove mutants` (`mutants-runner`), and `--profile` (`profile-run`).
