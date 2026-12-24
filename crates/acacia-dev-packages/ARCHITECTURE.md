# acacia-dev-packages

The binary behind `just packages`: it checks the engine package catalog
against the manifests and managed sources generated from it, prints the
editor build plan, and captures the engine source identity.

Package: none. Zone: dev.

## Responsibilities

- A thin command layer over `acacia-engine-packages`: the catalog,
  feature sync, managed source rules and editor build plans all live
  there; this crate parses options, runs them at the workspace root and
  prints reports.
- Drives the managed package contract: it writes the contract input and
  runs the .NET checker `dotnet/Acacia/PackageContract`.

## Layout

| Module | Responsibility |
|---|---|
| `src/main.rs` | Dispatch: `capture-identity`, `managed`, `sync`, `plan`, and the default compile-contract report |
| `engine_packages` | `engine_package_report`, `engine_package_sync`, `editor_build_plan`; their options and `shell_quote` |
| `managed_contract` | `run`: catalog consistency, `contract_input`, the `dotnet` build, self-test and contract run, with each command's log kept beside `REPORT`; the build's output is also written as it comes, so the step runner keeps its time out of the step's timeout |

## Key types

- `EnginePackageSyncOptions`: `--check` (default) or `--write`, and
  `--json`.
- `EditorBuildPlanOptions`: `--engine-profile` (default `core`, from
  `DEFAULT_ENGINE_PROFILE`),
  `--manifest-out`, and `--format` (`EditorBuildPlanFormat`: JSON or
  shell assignments).
- `ContractInput`: every catalog package with its define and
  requirements, every source file of the engine and editor assemblies
  with the packages it needs, the analyzer marker attributes
  (`MARKERS`, which `Directory.Build.props` compiles into both assemblies)
  under no requirement, and the generated types, serialized as the
  .NET checker's input. The C# test projects the catalog also maps build
  against those assemblies, so they are not part of the input.

## Flow

1. Default: `engine_package_contract_report` runs the sync check below
   plus the catalog contracts in `acacia-engine-packages` (editor build
   profiles, managed defines, dependency entries and model, crate
   ownership closure, `edge-feature-purity`) and fails on any mismatch.
2. `sync`: `engine_package_sync_reports` checks, or with `--write`
   rewrites, the generated Cargo features, managed source rules, editor
   crate links and package FFI links.
3. `plan`: resolves an engine profile into enabled packages, the Cargo
   features of each build context and the managed defines.
4. `managed`: refuses an inconsistent managed source catalog, builds the
   contract tool, runs its `--self-test`, then the contract over every
   dependency-valid package selection, and requires `REPORT`.

## Invariants and decisions

1. The catalog in `crates/acacia-engine-packages/catalog/packages.toml`
   is the source; only `sync --write` writes tracked files, and only the
   generated sections and files derived from it.
2. `managed` takes no profile filter: it checks the general contract
   for every package selection, so one profile cannot hide a missing
   reference in another.
3. `--help` works with no workspace and no external tools.

## Dependencies

- `acacia-engine-packages` (catalog, feature sync, managed sources,
  build plans), `acacia-engine-identity` with `capture`,
  `acacia-dev-support`.
- `acacia-dev-catalog` only as a dev-dependency, for the live step list.
- Dependents: none by Cargo; `acacia-dev-check` runs its
  `capture-identity` command from
  `crates/acacia-dev-check/src/cargo_hack/snapshot.rs`.

## Testing

- `src/tests/`: option parsing and plan resolution (`cli`), and
  `managed_contract`, which checks the contract input and that a `fast`
  step runs `managed`. `tests/integration/command_help.rs` checks every
  help spelling through `assert_command_help`.
  `tests/integration/plan.rs` checks the runtime package features in
  both output formats through the binary.
- Steps: `breadth.acacia-dev-packages`, `fast.engine-package-sync`,
  `fast.managed-package-contract`.

## Entry points

- Binary `acacia-dev-packages`, run by `just packages` with no
  subcommand, `sync`, `plan` or `managed`.
- `capture-identity <root> <destination>`: writes and prints the engine
  source identity.
