# acacia-dev-catalog

The verifier's step catalog and the Cargo inventory it is checked against:
reads the `verify` recipes, generates the breadth and feature-coverage
rows, and guards that the steps run every test target the workspace has.

Package: none. Zone: dev.

## Responsibilities

- Reads the justfile's verifier recipes (`just --dump`) into
  `CatalogStep`s; a recipe with `id` metadata is a step and one with
  `rows` metadata expands to its family's generated rows.
- Generates the `breadth` and `feature-coverage` row families as the JSON
  lines `.config/just/run-steps` expands, with host gates, probes, needs,
  resources and waits.
- Builds the Cargo inventory (targets, features, feature-gated modules and
  their tests) by walking sources with `syn`, and checks every step
  against it.
- Checks the step package rule and prints the build group of each cargo
  test step.

## Layout

| Module | Responsibility |
|---|---|
| `step_catalog` | `CatalogStep`, `catalog_steps`, `full_catalog_steps`, `live_catalog_steps`, `named_steps`; recipe bodies (`src/step_catalog/body.rs`), the justfile dump, the shared fixture environment (`.config/just/fixture-env.json`) |
| `src/step_catalog/guard.rs`, `src/step_catalog/omissions.rs`, `src/step_catalog/deferred_targets.tsv` | `validate_cargo_test_targets`: the Cargo test target guard and the ledger of targets no step runs, each with its reason |
| `src/step_catalog/build_group.rs`, `src/step_catalog/build_folder.rs`, `src/step_catalog/cargo_test.rs` | `StepGroup`, `build_groups`, `print_build_groups`: which cargo test steps build the same executables and which build folders only some steps use |
| `rows` | `Row`, `Host`, `RowKind`, `Family`, `BIN_LANES`, `ROW_BIN_LANES`; `rows` prints a family |
| `src/rows/breadth.rs`, `src/rows/breadth/` | One breadth row per package outside `NAMED_STEP_PACKAGES` and `EXCLUDED_PACKAGES`, the explicit rows of `src/rows/breadth/policy.tsv` (including the core package for the C# NativeAOT test hosts), host labels, GPU test ownership, the rows without tests and `Capability` |
| `src/rows/feature_coverage.rs`, `cargo_hack` | Feature-check rows from `package_checks`: per-package feature selections and Windows support |
| `cargo_inventory`, `cargo_selection` | `CargoInventory`, `InventoryTarget`, `FeaturePredicate`, item macros that may add tests; `CommandSelection` and which targets and tests a cargo command runs |
| `source_modules`, `platform_cfgs`, `gpu_sources` | `ModuleTree` of every member target; packages whose sources test a host-distinguishing cfg; GPU test sources and their host gates |
| `package_steps` | `package_steps`, `check_step`: which engine packages a step's cargo command turns on |
| `covering` | `covering`, `reach`, `dependents`: the steps that check a change to some paths |
| `engine_profile` | `EngineProfilePlan`, `scoped_host_context`, `resolve_given_profile`, `derive_profile_from_paths`, `apply_to_steps`, `rewrite_step`, `rewrite_row_command`, `split_lint_command`: engine-profile resolution, change derivation, and scoped host command rewriting |
| `test_support` | Fixture inventories and steps for tests here and in dependents |

## Key types

- `CatalogStep`: id, tiers, host gate, probes, needs, resources, runner
  kind, engine packages, full-profile flag, profile rewrite/left-out state,
  environment, command, every line it runs, and the steps it waits for.
- `Row`: one generated step: cargo arguments, timeout, host, tiers,
  environment, waits and a `RowKind` (a libtest row with its suites and
  `Capability`, or a feature check with its lanes).
- `CargoInventory`: Cargo metadata of every member package plus the
  test-bearing modules of each target, read from sources.

## Flow

`acacia-dev-catalog breadth` or `feature-coverage` loads the workspace
inventory, generates the family's rows and prints one JSON line each;
the `rows-breadth` and `rows-feature-coverage` recipes expose them to the
step runner. `build-groups` prints each cargo test step's build group,
`package-steps` checks the step package rule and writes its violations,
`covering` prints the steps that check a change to a JSON array of
paths for the step runner's `--covering` filter, through the
`covering-steps` recipe, `engine-profile` resolves an explicit selector
or derives the minimum engine profile from changed paths, and
`with-benchmark-features` runs a cargo command with the benchmark
features and active engine profile of the packages it names.

## Invariants and decisions

1. Every cargo test step runs targets the workspace has; every target of
   a non-excluded package that no step runs is in the deferred-target
   ledger with a reason; every test group of a target a step runs is run
   by some step. `EXCLUDED_PACKAGES` omits packages from breadth rows,
   feature-coverage rows and target omissions.
2. Breadth rows and named steps split the packages: a package in
   `NAMED_STEP_PACKAGES` must be run by a named step with exact evidence,
   so the list cannot become an unverified allowlist.
3. A row's host is `any` unless its result can differ by host (a device
   or adapter probe, a host browser, running after a host-dependent step,
   or a platform cfg in its package's sources).
4. A row that tests a package in `BIN_LANES` holds that bin's lane, so it
   never rebuilds a bin another step is running.
5. The step package rule never blocks planning: it runs inside the
   `fast.engine-package-sync` step, not when the catalog loads, and
   writes its violations to target/step-package-rule/violations.json.
6. The module walk cannot expand macros, so it refuses an item macro that
   may add tests or modules unless every rule it reaches adds neither.
7. `supports_windows` is exhaustive: a workspace member needs an explicit
   choice. The download tooling uses the macOS/Linux feature lanes.
8. A red step names every test that failed: a cargo test step that runs
   tests under nextest, or more than one target under `cargo test`, has
   `--no-fail-fast`, and every libtest row gets it. `build-groups` lists
   each cargo test step the catalog refuses, so `just plan` shows all of
   them at once.
9. The step runner's zero-test guard judges every libtest row except
   those in `ROWS_WITHOUT_TESTS` (`src/rows/breadth/without_tests.rs`).
   Breadth rows fail to load while an entry names no row, or names a
   package's own row `breadth.<package>` although a target it runs holds
   a test, so a package that gains tests is judged again.
10. A change to a path checks every step whose cargo command builds or
    tests the member holding it (the innermost where members nest), or
    a member whose code depends on that one directly; a member that
    uses it only as a dev-dependency is checked only by steps that
    compile its tests. A feature-coverage row's package is its id's, and
    a `just prove` step builds acacia-dev-check, which `prove` runs.
    Dependents of dependents are not reached. A step whose cargo
    command cannot be read fails the selection rather than drop out.
11. In the step catalog only `catalog_steps` reads
    `ACACIA_ENGINE_PROFILE`; the parser takes the profile it rewrites for,
    so a test parses the same steps under any profile the runner exports.
    `full_catalog_steps` gives the steps as their recipes write them,
    whatever the profile, and keeps each root's parse for the process: a
    parse runs `just` and reads the cargo metadata, and formal and the
    tests read the catalog many times.
12. Under a narrow engine profile, default-features commands for the
    scoped hosts (`acacia-editor-app`, `acacia-editor-cli`,
    `acacia-editor-manifest`, `acacia-editor-shaders`,
    `acacia-play-child`, `acacia-cli`, `acacia-build`, `acacia-run`,
    `acacia-import`, `acacia-import-cli` and `acacia-test-runner`) are
    rewritten to `--no-default-features --features` for the profile's
    packages; `acacia-acceptance` stays excluded. A row that names the
    features its tests need is left out of a profile without them.

## Dependencies

- `acacia-engine-packages` (package specs and features),
  `acacia-module-files` (module declarations), `acacia-dev-fixtures`
  (fixture names and build folders), `acacia-bench` (benchmark registry),
  `acacia-dev-support`; `cargo_metadata`, `syn`, `toml`.
- Dependents: `acacia-dev-formal` (steps and inventory),
  `acacia-dev-policy` (module walk), `acacia-dev-check` (engine-profile
  resolution and feature-check matrix), `acacia-dev-packages` (live steps).

## Testing

- `src/tests/`: catalog pins, host labels, Cargo target selection, breadth
  and feature rows, platform cfgs, GPU and gated module inventories
  (including the play-child inspection package gates), step overlap,
  package steps, covering steps and engine-profile rewriting.
- Steps: `fast.dev-tests-catalog`; `fast.engine-package-sync` runs
  `package-steps`. No breadth step (`NAMED_STEP_PACKAGES`).

## Entry points

- The `acacia-dev-catalog` binary: `breadth`, `feature-coverage`,
  `build-groups`, `package-steps`, `covering`, `engine-profile`,
  `with-benchmark-features`; run by the `rows-breadth`,
  `rows-feature-coverage`, `build-groups`, `covering-steps` and
  `engine-profile` recipes in `.config/just/verify/rows.just` and by
  clippy recipes in `.config/just/lint.just`.
- Library: `catalog_steps`, `full_catalog_steps`, `live_catalog_steps`,
  `validate_cargo_test_targets`, `breadth_rows`, `feature_coverage_rows`,
  `CargoInventory::workspace`.
