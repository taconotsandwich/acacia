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
- Builds the Cargo inventory (targets, features, gated modules and their
  tests) with `syn`, and checks every step against it.
- Checks the step package rule; prints each cargo test step's build group.

## Layout

| Module | Responsibility |
|---|---|
| `step_catalog` | `CatalogStep`, `StepCatalogError`, `RecipeError`, `catalog_steps`, `full_catalog_steps`, `live_catalog_steps`, `named_steps`; recipe bodies (`src/step_catalog/body.rs`), the justfile dump, the shared fixture environment (`.config/just/fixture-env.json`) |
| `src/step_catalog/guard.rs`, `src/step_catalog/omissions.rs`, `src/step_catalog/deferred_targets.tsv` | `validate_cargo_test_targets`: the Cargo test target guard and the ledger of targets no step runs, each with its reason |
| `src/step_catalog/build_group.rs`, `src/step_catalog/build_folder.rs`, `src/step_catalog/cargo_test.rs` | `StepGroup`, `build_groups`, `print_build_groups`: which cargo test steps build the same executables and which build folders only some steps use |
| `rows` | `Row`, `Host`, `RowKind`, `Family`, `RowsError`, `BreadthPolicyError`, `BIN_LANES`, `ROW_BIN_LANES`; `rows` prints a family |
| `src/rows/breadth.rs`, `src/rows/breadth/` | One breadth row per package outside `NAMED_STEP_PACKAGES` and `EXCLUDED_PACKAGES`, the explicit rows of `src/rows/breadth/policy.tsv` (including the core package for the C# NativeAOT test hosts), host labels, GPU test ownership, the rows without tests and `Capability` |
| `src/rows/feature_coverage.rs`, `cargo_hack` | Feature-check rows from `package_checks` (`CargoHackMatrixError`): per-package feature selections and Windows support |
| `cargo_inventory`, `cargo_selection` | `CargoInventory`, `CargoInventoryError`, `ManifestTargetSettingError`, `SourceModelError`, `ItemMacroRuleError`, `InventoryTarget`, `FeaturePredicate`, item macros that may add tests; `CommandSelection`, `CargoSelectionError` and which targets and tests a cargo command runs |
| `source_modules`, `platform_cfgs`, `gpu_sources` | `ModuleTree` (`SourceModulesError`) of every member target, each file placed with whether only test builds compile it; packages whose sources test a host-distinguishing cfg (`PlatformCfgsError`); GPU test sources (`GpuSourcesError`) and their host gates |
| `package_steps`, `covering` | `package_steps`, `PackageStepsError`, `check_step`: which engine packages a step's cargo command turns on; `covering`, `Covering`, `CoveringError`, `reach`, `dependents`: the steps that check a change to some paths, the policy tests among them for any changed `Cargo.toml` or `Cargo.lock`; `src/covering/managed.rs`: `Project`, `ManagedProjectError`, `projects`, `holders` and `reach` of the C# projects outside the workspace |
| `engine_profile` | `EngineProfilePlan`, `EngineProfileError`, `scoped_host_context`, `resolve_profile`, `apply_to_steps`, `rewrite_step`, `rewrite_row_command`, `split_lint_command`: engine-profile resolution (a given selector, else the `core` default), scoped host command rewriting, and leaving out a `needs=dotnet` step whose `packages=` the profile lacks or whose tests it does not build (`src/engine_profile/dotnet_tests.rs`) |
| `test_support` | Fixture inventories and steps for tests here and in dependents |

## Key types

- `CatalogStep`: id, tiers, host gate, probes, needs, resources, runner
  kind, engine packages, profile state, environment, command, lines, and
  the steps it waits for.
- `Row`: one generated step: cargo arguments, timeout, host, tiers,
  environment, waits and a `RowKind` (a libtest row with its suites and
  `Capability`, or a feature check with its lanes).
- `CargoInventory`: Cargo metadata of every member package plus the
  test-bearing modules of each target, read from sources.

## Flow

`breadth` and `feature-coverage` load the workspace inventory and print one
JSON line per generated row for the `rows-breadth` and
`rows-feature-coverage` recipes. `build-groups` prints each cargo test
step's build group, `package-steps` checks the step package rule and writes
its violations, `covering` prints the steps that check a change to a JSON
array of paths for the step runner's `--covering` filter, `engine-profile`
resolves a selector, or `core` when it is empty, and `with-benchmark-features`
runs a cargo command with the benchmark features and active engine profile
of the packages it names.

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
4. `BIN_LANES` serializes steps that share a mutable Cargo binary path.
   Playback uses the isolated publication from `video.fixture-generator`.
5. The step package rule never blocks planning: it runs inside the
   `fast.engine-package-sync` step, not when the catalog loads, and
   writes its violations to target/step-package-rule/violations.json.
6. The module walk cannot expand macros, so it refuses an item macro that
   may add tests or modules unless every rule it reaches adds neither.
7. `supports_windows` is exhaustive: a workspace member needs an explicit
   choice. The download tooling uses the macOS/Linux feature lanes.
8. A red step names every test that failed: a cargo test step that runs
   tests under nextest, or more than one target under `cargo test`, has
   `--no-fail-fast`, as does every libtest row. `build-groups` lists each
   refused cargo test step, so `just plan` shows all of them at once.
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
11. A change also checks the steps that build a C# project holding it: a
    tracked `*.csproj` no member holds. A project holds its folder (the
    innermost wins), what its items and imports link from outside it, and
    `Directory.Build.props`, `Directory.Build.targets` and `global.json` at
    or above it. A step builds the project its `dotnet build|test` names,
    every library (no test project or executable) if it is a cargo step that
    needs dotnet, what its producers build, and what those reference. A path
    nothing holds is named, as is one whose projects no step builds.
12. Only `catalog_steps` reads `ACACIA_ENGINE_PROFILE`; the parser takes
    the profile it rewrites for, so a test parses the same steps under any
    profile. `full_catalog_steps` gives the steps as their recipes write
    them and keeps each root's parse for the process, since a parse runs
    `just` and reads cargo metadata and formal and the tests read it often.
13. Under a narrow engine profile, default-features commands for the
    scoped hosts `scoped_host_context` maps are rewritten to
    `--no-default-features --features` for the profile's packages. A row
    naming the features its tests need is left out of a profile without
    them.
    A `dotnet test` step is left out when every test its filter names is
    in a source `managed-sources.toml` keeps out of the profile's build.
    One whose tests cannot be told runs, a filter no source answers to
    among them, so a misspelled filter still fails.
14. `resolve_profile` alone applies the verifier's default profile: no
    selector resolves the bundled `DEFAULT_ENGINE_PROFILE` (`core`) as
    `default`, a given selector wins as `given`, and `full` runs only when
    named. No profile is derived from the paths a change touches.

## Dependencies

- `acacia-engine-packages` (package specs, features, managed sources),
  `acacia-module-files` (module declarations), `acacia-dev-fixtures`
  (fixture names and build folders), `acacia-bench` (benchmark registry),
  `acacia-dev-support`; `cargo_metadata`, `roxmltree`, `syn`, `toml`.
- Dependents: `acacia-dev-formal` (steps and inventory),
  `acacia-dev-policy` (module walk), `acacia-dev-check` (engine-profile
  resolution and feature-check matrix), `acacia-dev-packages` (live steps).

## Testing

- `src/tests/`: catalog pins, host labels, Cargo target selection, breadth
  and feature rows, platform cfgs, GPU and gated module inventories, step
  overlap, package steps, covering, engine profiles and registry coverage.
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
