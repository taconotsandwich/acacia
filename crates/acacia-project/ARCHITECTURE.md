# acacia-project

The project model the tools share: `acacia.toml` and its settings files,
project scaffolding from the samples, the native plugin builds (the Play
image, editor images and importer snapshots), bundle staging and tag
renames across authored files.

Package: none. Zone: tooling.

## Responsibilities

- Parses and validates `acacia.toml` into `ProjectManifest`, including the
  engine package selection, which it resolves through
  `acacia-engine-packages`.
- Creates projects by copying a canonical sample and rewriting it for its
  name, packages and C# project files (`Sdk="Acacia.Sdk"` and `global.json`).
- Builds a project's Rust code: native plugins, the generated executable
  that links the project's script crates (the Play image), the editor
  image and editor native plugins, and host importer snapshots. Each is
  published whole into the project cache from `acacia-paths`.
- Stages `[bundle]` native libraries and resources for a packaged bundle
  and for an editor Play session with one set of rules.
- Holds no editor, runtime or world state; every function takes a project
  directory.

## Layout

| Module | Responsibility |
|---|---|
| `manifest` | `ProjectManifest` and its sections; `load_persistence_settings`; project name and directory validation; `src/manifest/build_config.rs` holds `[build.host]` (`HostProfileSelectError`), `[build.release]`, `[build.features]`; `src/manifest/native_build.rs` holds `[build.native.<id>]` |
| `scaffold` | `create_project` and `create_project_with_packages`; `src/scaffold/sample_templates.rs` reads the samples catalog of `acacia_paths::engine_source_root`, which gives each sample its label, description, icon name and order (`TemplatePreset`); `dotnet_project` writes `Sdk="Acacia.Sdk"` csproj, sln and `global.json` (pinning `.NET` SDK and `Acacia.Sdk`); `rust_project` anchors plugin path dependencies and gives a plugin's `acacia` dependency the dimensions the project's packages imply |
| `native_plugins` | `resolve_native_plugins`, `prebuilt_native_plugins`, `DeclaredNativePlugin`, `ResolvedNativePlugin`, `NativePluginError`; `cargo_graph` asks `cargo metadata` for a crate's workspace root and target directory and `cargo tree` whether it links the script API (a direct dependency on `acacia-script-rs`, or on `acacia` with the `script` feature the crate itself turns on, which the facade's inverted feature tree shows); `crate_names_script_api` reads the same from the crate's own manifest and the project workspace's entries it inherits, without Cargo; `engine_dependencies` refuses a runtime project's plugin crate of any kind that names an engine crate other than `acacia` |
| `native_plugins::play_image` | `ProjectImageBuild`, `ProjectImageBuildOptions`, `ProjectTestImage`, `ProjectPlayImage`, `PlayImageError`, `PlayImageBuildError`; `benchmarks` (`PlayImageBenchmarkError`) with `benchmarks` |
| `native_plugins::editor_image`, `native_plugins::editor_native` | The Rust editor plugin image (`EditorImageError`); the plugins opted in to the editor process (`EditorNativeImageError`) |
| `engine_snapshot` (in `native_plugins`) | `retain`, `inventory`, `RetainedSource`, `EngineSnapshotError`: the engine source as a copy |
| `engine_source`, `shared_build`, `host_artifact`, `runtime_build` (in `native_plugins`) | `EngineSource` pinning (`EngineSourceError`); `SharedBuildDir`; `prepare_host_importer_artifacts`; `build_runtime_plugins` |
| `native_build` | `run_native_build_steps`, `run_host_dev_native_build_steps`, `bundle_with_native_build_outputs`, `NativeBuildContext`, `AndroidNativeToolchain` |
| `platform` | Minimum OS versions shared across builds, bundles and native build steps (`MACOS_MIN_OS_VERSION`, `IOS_MIN_OS_VERSION`, `ANDROID_MIN_OS_VERSION`, `default_min_os_version`) |
| `native_plugin_features` | `NativePluginFeatures`, one plugin's Cargo feature selection for every build kind |
| `bundle_staging` | `stage_native_libraries`, `stage_resources`, `stage_editor_play_native_payload`, `StagedDestinations` |
| `classification` | `tag_reference_changes`, `apply_changes`, `ClassificationError`, `TagMembershipRenameError`: tag renames as checked, reversible file edits |
| `cargo_workspace`, `toolchain` | The workspace and profiles a project owns (`ProjectWorkspaceError`), the engine source root's for the built-in tool apps; editor launch commands, ASIO and MinGW tool lookup |

## Key types

- `ProjectManifest`: every table of `acacia.toml`, unknown keys refused.
  `[engine.packages]` is required, and bundle paths must be
  project-relative and stay inside the project.
- `BuildFeaturesSection` maps project switches to runtime Cargo features
  for every profile. The build pipeline resolves target and content
  capabilities and applies the profile-specific hot reload and tracing.
- `ImportCacheRetry`: `[assets] import_cache_retry`, `once` by default or
  `off`; whether an import clears a stale cache entry and imports its
  source again.
- `DeclaredNativePlugin`: a `[native_plugins]` crate as the project and
  its own `Cargo.toml` declare it: key, package and library names, crate
  directory, Cargo manifest and features. It has no workspace facts;
  host importer and editor plugin builds use it as it is. In a runtime
  project it exists only for a crate that passed `engine_dependencies`.
- `ResolvedNativePlugin`: a `DeclaredNativePlugin` after `cargo metadata`
  and `cargo tree`, built only by `resolve_native_plugins_for_target`. It
  adds `workspace_root`, `target_directory` (where Cargo writes output;
  workspace, `CARGO_TARGET_DIR` and `build.target-dir` apply) and
  `links_script_api`, whether Play links it statically into the Play
  image instead of loading it as a library: whether it depends on
  `acacia-script-rs`, or on `acacia` with the `script` feature it turns on
  itself. Cargo unifies features, so another crate in its graph turning the
  feature on does not count. A crate that names `acacia` without the
  feature links no script API and loads as a library. `dylib_path` is the one rule
  for its dev-profile library, shared by `build_runtime_plugins`, Play
  and the freshness check.
- `EngineSource`: the engine source (a checkout or an installed
  snapshot) a project's scripts build against and its `EngineBuildIdentity`.
- `ProjectImageBuild`: one Play or inspection image build, holding the
  project's build lock and a `SharedBuildDir`. `ProjectPlayImage` is what
  it publishes and what Play loads.
- `FileChange`: one file's bytes before and after an edit.

## Flow

`build_runtime_plugins` resolves the plugins, then builds each plugin
that does not link the script API as a library under its own build lock.
The script crates, if any, go to `ProjectImageBuild::generate`, which pins
the `EngineSource`, picks the shared build directory and writes a generated
crate whose Play and test manifests forward `gamepad`, `input-maps` and
`node-references` to `acacia-play-child` and `acacia-runtime`.
`ProjectImageBuild::command` builds it, and `publish` copies the executable
into its digest directory, checks `--emit-script-manifests` and
`--emit-editor-declarations` and writes `current.json` last.
`editor_native::build` then publishes editor plugins. `acacia-build` and
`acacia-test-runner` drive `ProjectImageBuild`: `ProjectTestImage::App`
uses `play/tests` (`project-tests`) and `ProjectTestImage::Editor` uses
`play/editor-tests` (`editor-project-tests`), importing via the worker.

## Invariants and decisions

1. A published image is complete or absent. Outputs are written to a
   pending name and renamed; `current.json` is replaced only after
   compilation and metadata succeed and the target, image mode, packages
   and effective switch fingerprint still match. Failure leaves the old
   pointer intact. Server and inspection builds never replace it.
2. Images are content addressed by the executable digest, and metadata
   that changes without a different executable is an error.
3. Scripts build only against the engine the editor was compiled from, at
   `acacia_paths::engine_source_root`: `EngineSource::require_current`
   compares identities; two dirty trees match only in the same directory.
4. Engine build units are shared between projects. `SharedBuildDir` keys
   a Cargo build directory by engine, toolchain and target, holds a shared
   lock on it while in use, and prunes the least recently used directories
   beyond three only when no build holds one.
5. Loading an image or editor image checks that it belongs to this
   project, its plugin set, its cache directory and an unchanged engine
   (`PlayImageError::EngineChanged`); a mismatch asks for a rebuild
   instead of loading stale code. Project open never compiles a Play image.
6. Importer and editor plugin libraries are published as immutable
   snapshots under their digest, and refused before publication when they
   link dependencies the loader cannot use.
7. `apply_changes` checks every file still holds the expected bytes
   before writing, writes atomically and rolls back written files on an
   error; the same changes applied in reverse undo it.
8. Bundle and Play staging share the platform filters and the
   destination reservations, so a collision fails in both; reservations
   are case-insensitive on Windows and Apple platforms.
9. An engine source copy (`engine_snapshot::retain`) holds exactly the
   files Git tracks, with their working-tree content, and `vendor/`
   without its download caches; a tracked file is copied whatever its
   path names, so a tracked `target/` source module ships. A tracked file
   that is missing, or a checkout without `vendor/`, fails the copy, as
   does a source or identity that changes while copying. A tree without
   `.git`, such as a copy, is every file in it. Untracked files never
   ship. The play image benchmark's retained source is the same copy.
10. A runtime project's `[native_plugins]` crates name no engine crate
    but `acacia`, whatever their kind: an importer plugin finds its API in
    `acacia::editor::assets` and an editor plugin in `acacia::editor`,
    beside the plugin ABI in `acacia::plugin`. `engine_dependencies::check`
    reads the plugin's manifest and every path crate it reaches through
    normal and build dependencies, without running Cargo, before any
    build; an engine crate is a name with `crates/<name>/Cargo.toml`
    under `acacia_paths::engine_source_root`. Dev-dependencies, optional
    dependencies only the `acacia-tests` feature turns on (when neither
    another feature nor the project's `features` turns that on), tool
    projects and `[editor_plugins]` are not checked. The refusal
    (`NativePluginError::InternalEngineDependency`) names the facade
    modules and features to use instead, every module the crate feeds
    (one per dimension where its script module splits them), read from
    the top-level `pub use <crate>::script as <module>`,
    `pub use <crate>::script::<module>` and `pub use <crate> as <module>`
    lines of the facade's `src/lib.rs`, the `pub use <crate>::script::...`
    lines inside a module it declares, such as `editor::assets`, with the
    `#[cfg]` of the line or of the innermost module with one, and the
    package catalog. A crate fed into a module and its submodules is
    named by the outermost.

## Dependencies

- `acacia-engine-packages` (package resolution), `acacia-paths` (cache
  and install directories, atomic writes), `acacia-engine-identity`
  (engine identity and toolchain), `acacia-process-supervisor` (cancellable
  processes and lock waits), `acacia-file-lock`, `acacia-fs`,
  `acacia-dylib` (library names, importer dependency checks),
  `acacia-asset` (digests), `acacia-script-manifest` (Play metadata),
  `acacia-api-desc` (tag field ids), `acacia-core`.
- Dependents: `acacia-build`, `acacia-run`, `acacia-cli`,
  `acacia-test-runner`, `acacia-import`, `acacia-import-cli`,
  `acacia-launcher`, the editor crates (`acacia-editor`,
  `acacia-editor-host`, `acacia-editor-runtime`, `acacia-editor-play`,
  `acacia-editor-cli`, `acacia-editor-app`, `acacia-editor-manifest`),
  several domain editor crates and the dev tools.

## Features

- `benchmarks`: compiles `native_plugins::play_image::benchmarks` for the
  `play_image_reuse` example, which the `play-image-reuse` benchmark in
  `benchmarks.toml` runs. Prepared inputs and retained source snapshots
  each require their current manifest version.

## Testing

- `src/tests/` mirrors the modules. Tests that build real plugins,
  images or C# projects are `#[ignore]` and run by named steps;
  `src/tests/toolchain_support.rs` checks which Rust toolchain a build
  command selects; `tests/fixtures/` holds workspace test fixtures. `src/proofs/classification.rs` holds Kani proofs of
  tag membership renames.
- Steps: `breadth.acacia-project`,
  `breadth.acacia-project.managed-output-exclusions`
  (`scaffold::tests::redirected_outputs_exclude_conventional_bin_and_obj_compile_items`),
  `editor.play-image-reuse`
  (`a_second_project_compiles_no_engine_units`) and `kani.classification`.

## Entry points

- Library only; `DEFAULT_MATERIAL_UUID` names the project default
  material. `build.rs` records the target triple as `TARGET_TRIPLE`.
