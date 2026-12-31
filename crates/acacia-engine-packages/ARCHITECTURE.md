# acacia-engine-packages

The engine package catalog: which packages exist, which crates each owns,
the Cargo features every host crate gets for each package, and the
contracts that keep manifests, generated sources and C# source lists in
step with the catalog.

Package: none. Zone: tooling.

## Responsibilities

- Owns `catalog/packages.toml` (packages, their `requires`, owned crates,
  editor crates and the feature names and entries of every context),
  `catalog/managed-sources.toml` (which C# files each package selection
  compiles, in the engine and editor assemblies and in the C# test
  projects built against them) and the editor build profiles in
  `profiles/editor/`.
- Resolves a package selection into its `requires` closure, and turns it
  into Cargo features, managed defines, editor plugins and bundle
  artifacts for each host crate.
- Generates and checks what follows from the catalog: the package
  features of every host manifest, the `.PackageSources.props` beside
  each managed project, and the registration modules of editor crates and
  package FFI. `just packages sync --write` rewrites them; the check only
  reports drift.
- Holds the dependency contracts the package model rests on. It reads
  manifests itself and runs Cargo only for `cargo metadata` in the
  `managed-server-headlessness` contract.

## Layout

| Module | Responsibility |
|---|---|
| `catalog` | Parses the embedded catalog once into `EnginePackageSpec`s, rejects a malformed one, `catalog_hash`; `src/catalog/editor_crates.rs` checks editor crate lists, `src/catalog/server_dropped_dependencies.rs` the dependencies a server drops |
| `resolution` | `resolve_engine_packages` and `resolve_editor_engine_packages`: the `requires` closure, `EnginePackageError` |
| `features` | `CargoFeatureContext`, `cargo_feature_context_for_crate`, base and package features, generated defaults, host dependency forwards, and which packages run in a player or a server (`engine_packages_for_role`) |
| `role_asset_types` | `RoleAssetTypes`: the asset types a project's client or server loads, and the dependencies that role does without (`drops_dependency`) |
| `compiled` | `emit_compiled_packages` for build scripts and `first_uncompiled_package` for hosts that refuse a package they lack |
| `profiles`, `editor_build_plan`, `manifest` | Editor build profiles and `*` expansion; `resolve_editor_build_plan`, `EditorBuildPlanError`; `EditorPackageBuildManifest` (`editor-package-build.json`) |
| `managed`, `managed_sources` | C# defines per package, the defines of a whole managed build (`managed_build_defines`: its package filter and a server's `ACACIA_SERVER`) and the editor engine assembly sniff; `ManagedSourceCatalog`, `ManagedSourceError` and the generated props; `src/managed_sources/props_check.rs` |
| `editor_crate_links`, `package_ffi_links` | Generated `package_editors.rs` modules (including `LinkedPackageEditor` entries for `EditorApp`), `acacia-render-integration`'s `package_shaders.rs`, and `crates/acacia-runtime/src/package_ffi.rs` (deduplicating shared `-ffi` crates under the union `any(...)` guard of their owning packages, and registering the `asset_types` of a package without one as types managed code may request) |
| `platform` | `PLATFORM_BUILD_TARGETS` and `host_platform_package_id` |
| `cargo_workspace` | `CargoWorkspace`, `CargoWorkspaceError`: the workspace manifest model, resolving features the way Cargo does without running it, and what turned each one on |
| `feature_sync` | `ENGINE_PACKAGE_FEATURE_CONTEXTS`, `FeatureSyncError`, the sync and contract reports; `src/feature_sync/contracts/` holds each contract |

## Key types

- `EnginePackageSpec`: one catalog entry, leaked to `'static` so every
  query returns borrowed slices. `EnginePackageKind` separates the one
  required package from optional ones.
- `ResolvedEnginePackages`: the requested ids in order and the sorted
  enabled closure; `requested_roots_for` names which request pulled a
  package in.
- `CargoFeatureContext`: one variant per host crate (runtime, import,
  editor app and CLI, play child, build, run, test runner,
  CLI, facade, ...). `ENGINE_PACKAGE_FEATURE_CONTEXTS` ties
  each to its `Cargo.toml`.
- `EditorBuildPlan`: a resolved editor selection with its bundle
  artifacts and the `EditorPackageBuildManifest` an editor build records.
- `EnginePackageContextReport` and `EnginePackageSyncReport`: one named
  check with its mismatches; `acacia-dev-packages` prints them.

## Flow

`acacia-dev-packages` calls `engine_package_contract_report`. It first
runs `engine_package_sync_reports`: host manifests' generated features,
`acacia-dev-bundle`'s `headed` feature, managed source props, editor crate
links and package FFI links, writing them when asked. It then adds:
`editor-build-profiles`, `managed-defines`, `cargo-dependency-entries`,
`engine-dependency-model`, `crate-ownership-closure`,
`managed-server-headlessness`, `edge-feature-purity` and
`headed-bundle-features`.

## Invariants and decisions

The manifest default selection includes input settings authoring.
Package entries select input independently of settings authoring.

1. The catalog is the single source. Host manifests carry their package
   features below a generated marker, and anything the catalog does not
   generate in those features is a mismatch.
2. A crate belongs to at most one package unless it is in
   `ALLOWED_SHARED_CRATES`; editor crates are among their package's
   crates and editor runtime crates among its editor crates. A catalog
   that breaks this panics at parse time.
3. `acacia-core` (`REQUIRED_ENGINE_PACKAGE`) is always enabled and may not
   be listed; unknown ids, duplicates and `requires` cycles are errors.
4. `crate-ownership-closure`: a non-optional first-party edge is legal
   only when a package owning the target is within the source crate's
   reach (its owners and their `requires` closures; the required packages
   for a crate no package owns). Only optional edges package features
   forward reach further: the UI package's `ui` to the runtime's Rust
   script host, and the video package's per-target hardware decoders.
5. `edge-feature-purity`: no crate a game build of `acacia-runtime` or `acacia` links may turn on
   `authoring`, a `-authoring` feature or a feature named `editor...` on a first-party edge, or on
   itself through its own features. Build dependencies are exempt because the workspace resolver
   keeps their features apart; the contract checks that the resolver is 2 or 3.
6. Server runtime features are opt-in per package (`server_runtime_features`), so a presentation
   package does not reach a dedicated server. `managed-server-headlessness` follows every forward of
   them and refuses, with its path, a client feature or more of a client crate than its `asset-data`.
   `settings_providers` names the settings keys a package's plugins register: builds
   and Play leave out a file none of the role's packages reads (`engine_packages_read_settings`).
   `asset_types` names those its loaders read, packed only for a role running such a package.
   `server_dropped_dependencies` names, per asset type of the package, the dependency types its
   server loader never asks for; an entry for a type its package does not load fails the catalog.
   `RoleAssetTypes` is the one place that reads both: a server drops those edges and a node's edges
   to types outside the role, and a build refuses any other to a type the server does not load.
7. `catalog_hash` covers the package catalog and the managed source
   catalog, so an editor build manifest goes stale with either. The catalog,
   editor build profiles and editor build manifests each check their schema.
8. Managed props conditions must select exactly the files `ManagedProjectSources::selected_files`
   selects, for every bundled profile and single-package closure, so one define cannot match another
   by substring.
9. Generated Cargo defaults include every base feature for the host. `scoped_cargo_features` selects
   base features whose required packages are enabled, then adds the package features for that host.
   `PlayChild`'s base features are `play-backend`, `gamepad`, `input-maps` and `node-references`.
10. `acacia-rendering` enables `acacia-import/shader-compiler` only on
    pipeline host contexts (`editor-app`, `editor-cli`, `import-cli`, `build`) and never in
    `import_feature_entries`, keeping shader AOT compilers out of
    `acacia-import-worker`.
11. `EditorCli`, `EditorApp` and `PlayChild` forward every package feature
    to `acacia-editor-shaders`. `headed-bundle-features` syncs `acacia-editor`, `acacia-dev-bundle` `headed` and `justfile` `bundle`.

## Dependencies

- No workspace crates; `serde`, `serde_json`, `thiserror`, `toml`, `toml_edit`.
- Dependents: the hosts it generates features for read it in build
  scripts or at run time (`acacia-build`, `acacia-import`,
  `acacia-editor-shaders`, `acacia-editor-runtime`, `acacia-editor`,
  `acacia-editor-host`, `acacia-editor-manifest`, `acacia-project`,
  `acacia-launcher`, `acacia-zone-editor`), and the repository tools
  `acacia-dev-packages`, `acacia-dev-catalog` and `acacia-dev-bundle`.

## Testing

- `src/tests/` mirrors the modules and reads the host manifests through
  the crate's own manifest reader; `tests_manifest_features.rs` resolves every server feature
  with Cargo; `src/tests/managed/test_fixture.rs` builds managed assemblies for the sniff.
- Steps: `breadth.acacia-engine-packages`, `fast.managed-source-tests`
  (`managed_sources::tests::`), `fast.managed-engine-sniff`
  (`managed::tests::`), and `fast.engine-package-sync` and
  `fast.managed-package-contract`, which run the contracts through
  `acacia-dev-packages`.

## Entry points

- `just packages`, `just packages sync [--write]` and `just packages plan`
  through `acacia-dev-packages`.
- `emit_compiled_packages` in the build scripts of `acacia-build` and
  `acacia-import`.
