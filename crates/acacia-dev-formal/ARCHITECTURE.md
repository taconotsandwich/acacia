# acacia-dev-formal

The repository tool that turns the live verifier catalog into formal
validation evidence: the action inventory, the validation catalog and
completeness inventory that `acacia-validation` gates, the Kani proof
run, and the Miri run.

Package: none. Zone: dev.

## Responsibilities

- Derives every catalog it writes from the step catalog of
  `acacia-dev-catalog` as its recipes write it (`full_catalog_steps`),
  so the formal records cannot drift from the steps the verifier runs.
  The release scope it judges belongs to the whole engine, so the engine
  profile the runner exports does not change what it reads: a narrow
  profile's rewrite of one step to another's command is not a duplicate
  definition.
- Runs the pinned Kani verifier on a registry of proof harnesses and the
  pinned Miri on a registry of unsafe-bearing suites, and fails on any
  finding or incomplete run.
- Owns no validation rules: the catalog, projection and completeness
  types and their checks live in `acacia-validation`.

## Layout

| Module | Responsibility |
|---|---|
| `src/main.rs` | The command line: `actions`, `formal-materialize`, `kani`, `miri` |
| `actions`, `src/actions/catalog` | `ACTIONS`: each user action (`ActionSpec`: id, category, display, `CaseKind` cases) and its coverage from the live projection: disposition, evidence, requirements, verifier steps and the tiers that run them |
| `formal::catalog`, `formal::bindings` | The `ValidationCatalog`: one evidence definition `formal.<step id>` per test-bearing step, one `testing.verifier.<domain>` requirement per entry of `DOMAINS`; `src/formal/registry/action_bindings.tsv` binds each action to evidence with a disposition |
| `formal::projection` | `build_projection`: binds each test-bearing step to its evidence, command and producer inputs, and builds the `CatalogProjection` |
| `formal::inventory` | The `CompletenessInventory`: workspace subjects (`coverage`), the feature configurations each cargo step reaches (`reachability`), bound evidence (`evidence`), and reviewed exclusions for custom builds, benchmarks and release scope (`exclusions`), omitting packages in `acacia_dev_catalog::rows::EXCLUDED_PACKAGES` |
| `formal::materialize`, `formal::artifacts` | `formal-materialize`: writes the catalog and inventory artifacts as one pair |
| `kani` | `registry::GROUPS` of packages and harnesses, the Kani run, `export::qualify` of each export, the whole-tree source identity (`source`), and the report (`report`) |
| `miri` | `cargo miri test` over `PACKAGES` with `MIRIFLAGS`, and the reading of its output |

## Key types

- `ActionSpec` and `ActionCoverage`: an action as the catalog lists it,
  and what the projection says covers it.
- `CatalogEvidenceRecord`: one test-bearing step's evidence id and the
  environment it requires; the catalog is built from these alone.
- `kani::registry::Group` and `Proof`: a package, its harness names and
  the scope each proof covers; `contract` serializes them with the pins.

## Flow

1. `formal-materialize` loads `full_catalog_steps` and `CargoInventory`, builds
   the catalog, the projection and the completeness inventory, and writes
   `validation-catalog.json` (`FORMAL_CATALOG_ARTIFACT`) and
   `completeness-inventory.json` (`FORMAL_INVENTORY_ARTIFACT`) under
   target/acacia-dev/formal.
2. `acacia-validation`'s `check-structure` gates that pair.
3. `kani` checks the pinned verifier, hashes the source tree, runs each
   `Group` with exact harness names, qualifies every export and writes
   the classification report (`kani::ARTIFACT`) under
   target/verification/kani.

## Invariants and decisions

1. A test-bearing step and its evidence id correspond one to one; a step
   whose environment differs from its evidence, or two steps that bind
   the same execution, fail the projection. Maintenance steps are not
   test-bearing.
2. The declared `DOMAINS` and the domains the live steps register must be
   equal, and each domain needs evidence. `gpu-software` steps join the
   `gpu` domain.
3. Covered means a reviewed evidence binding, not scenario-level semantic
   proof; `actions_json` says so in its `coverageModel`.
   Performance targets such as `acacia-ui-layout`'s `ui_layout` are
   accounted for by a target-specific exclusion in
   `src/formal/inventory/exclusions/benchmarks.rs`.
4. `formal-materialize` takes no paths. It clears both artifacts first
   and writes each through a temporary file, and on any failure removes
   both, so a half-written pair never survives.
5. A Kani report qualifies only against the current source identity, the
   registry contract and every expected harness; `report::save` checks it
   before writing.
6. Miri: any undefined behavior fails even when the process succeeds; an
   unsupported operation is incomplete, not a pass; a package with failing
   or zero tests fails. Leak checking is off and isolation disabled, for
   the reasons in `MIRIFLAGS`'s doc comment.
   Tests that read a linker-generated distributed slice are skipped by
   name per package, since Miri cannot interpret one.
7. A Kani check belongs to a harness by its function name, not its file: a
   harness a macro defines names the macro's file as its source, and its
   checks name the file that expands it.
8. `kani` and `miri` run cargo through `run_relayed_command`, which
   writes cargo's output as it comes. The step runner reads cargo's build
   lines there, so the time cargo builds harnesses and suites stays out
   of the step's timeout and the timeout bounds the proofs and the
   interpretation.

## Dependencies

- `acacia-dev-catalog` (`step_catalog`, `cargo_inventory`),
  `acacia-validation` (catalog, projection and inventory types),
  `acacia-dev-fixtures` (`Fixture::named` build arguments for
  reachability), `acacia-dev-support` (workspace paths, `dev_tools` pins,
  `kani_setup`, process helpers). In tests, `acacia-process-supervisor`
  (`write_executable` for the fake Cargo they run).
- Listed in `TOOLS`, so `ci_tools_do_not_link_engine_crates`
  (`dependency_contract`) keeps engine crates out of its closure.
- Dependents: none; the justfile and the verify recipes run its binary.

## Testing

- `src/tests/` holds the unit tests, mounted beside each module; many run
  against the live catalog and workspace. `tests/integration/main.rs`
  checks command help without a workspace or external tools and Kani
  invocation timeout calculation with a fake cargo wrapper.
- Steps: `fast.dev-tests-formal`. In `NAMED_STEP_PACKAGES`, so it has no
  breadth step. `formal.materialize-structure`, `kani.classification` and
  `soundness.miri` run its commands.

## Entry points

- The `acacia-dev-formal` binary: `actions` (`just check actions`),
  `formal-materialize`, `kani` and `miri` (`just prove kani|miri`, through
  the `kani.classification` and `soundness.miri` steps).
