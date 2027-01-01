# acacia-project

The project model the tools share: `<name>.acaprj` and its settings files, Play
plans, project scaffolding, native plugin builds (Play image, editor native
plugins), bundle staging and tag renames in authored files.

Package: none. Zone: tooling.

## Responsibilities

- Parses and validates `<name>.acaprj` into `ProjectManifest`, including the
  engine package selection, resolved through `acacia-engine-packages`.
- Creates projects by copying a sample and rewriting it for its name,
  packages and C# project files (`Sdk="Acacia.Sdk"`, `global.json`). The
  copied files are the user's to edit even when the sample is read-only, as
  in an installed engine; on Unix they keep the sample's executable bits.
- Builds a project's Rust code: native plugins, the generated executable
  that links the project's script crates (the Play image) and the editor
  native plugins, each published whole into the project cache from
  `acacia-paths`. A project's editor code is C#: no Rust of a project is built
  into the editor.
- Stages `[bundle]` native libraries and resources for a packaged bundle
  and for an editor Play session with one set of rules.
- Describes and resolves Play plans; starting them is up to supervisors.
- Holds no editor, runtime or world state; functions take a project directory.

## Layout

| Module | Responsibility |
|---|---|
| `manifest` | `ProjectManifest` (`<name>.acaprj`, `PROJECT_MANIFEST_EXTENSION`, `find_project_manifest`, `manifest_name_from_path`; project name derived solely from filename stem, `[project].save_name` / `effective_save_name` decouple save folders from project name, legacy `acacia.toml` refused without fallback) and its sections; `manifest/rename.rs` (`rename_project`, `ProjectRenameResult`); `load_persistence_settings`; project name and directory validation; default projects and packages folders (`default_projects_root`, `default_packages_root`); `build_config.rs` (`HostProfileSelectError`, `[build.release]`, `[build.features]`), `native_build.rs`, `launch.rs` (`LaunchTableError`), `engine_packages.rs` (`engine_packages_manifest_bytes`, `engine_packages_value`) |
| `play_plan` | `PlayPlan`, `InstanceSpec`, `InstanceTarget`, `InstanceView`: the `[[plans.<name>.instance]]` tables as written, and the name rule (`PlayNameError`); `src/play_plan/resolved.rs` checks and expands them (`ResolvedPlan`, `ResolvedInstance`, `PlayPlanError`); `src/play_plan/launch_text.rs` parses the references in launch values (`LaunchReference`, `ReferenceSource`, `LaunchTextError`) |
| `scaffold` | `create_project` and `create_project_with_packages`, which leave out a sample's generated `NuGet.Config` and go on without a repository where `git` is not installed; `src/scaffold/sample_templates.rs` reads the samples catalog of `acacia_paths::engine_source_root`, which gives each sample its label, description, icon name and order (`TemplatePreset`); `dotnet_project` writes `Sdk="Acacia.Sdk"` csproj, sln and `global.json` (pinning `.NET` SDK and `Acacia.Sdk`); `rust_project` anchors plugin path dependencies and gives a plugin's `acacia` dependency the dimensions the project's packages imply |
| `native_plugins` | `resolve_native_plugins`, `prebuilt_native_plugins`, `DeclaredNativePlugin`, `ResolvedNativePlugin`, `NativePluginError`; `apply_runtime_role`, the only code that sets or clears `ACACIA_SERVER` on a Cargo command (plugin builds, cargo graph probes, the Play image), from a `RuntimeRole`; `cargo_graph` asks `cargo metadata` for a crate's workspace root and target directory and `cargo tree` whether it links the script API (a direct dependency on `acacia-script-rs`, or on `acacia` with the `script` feature the crate itself turns on, which the facade's inverted feature tree shows); `crate_names_script_api` reads the same from the crate's own manifest and the project workspace's entries it inherits, without Cargo; `engine_dependencies` refuses a runtime project's plugin crate of any kind that names an engine crate other than `acacia` |
| `native_plugins::play_image` | `ProjectImageBuild`, `ProjectImageBuildOptions`; `ProjectTestImage` (`App` builds with `project-tests` in `tests`, `Editor` with `editor-project-tests` in `editor-tests`, Play test images installing `acacia_test::engine::ProcessCountingAllocator` unless `find_global_allocator_file` finds a plugin allocator and recording the omission reason otherwise, with `duplicate_global_allocator_note` for E0152 failures); `ProjectPlayImage`, whose `load_for_play` leaves a client that needs no image to the prebuilt child and whose `load_server_for_play` always answers with an image or an error; `role_image_root`; `PlayImageError`, `PlayImageBuildError`; `benchmarks` (`PlayImageBenchmarkError`) with `benchmarks` |
| `native_plugins::editor_native` | The plugins opted in to the editor process (`EditorNativeImageError`) |
| `engine_snapshot`, `engine_source`, `shared_build`, `image_store`, `host_artifact`, `runtime_build` (in `native_plugins`) | `retain`, `inventory`, `RetainedSource`, `EngineSnapshotError`: the engine source as a copy; `EngineSource` pinning (`EngineSourceError`); `SharedBuildDir`; `ImageLease`; `build_host_artifact` and `snapshot_prebuilt_artifact` for `editor_native`; `build_runtime_plugins`, `build_plugin_library` |
| `native_build`, `platform`, `native_plugin_features` | `run_native_build_steps`, `run_host_dev_native_build_steps`, `bundle_with_native_build_outputs`, `NativeBuildContext`, `AndroidNativeToolchain`; minimum OS versions shared across builds, bundles and native build steps (`MACOS_MIN_OS_VERSION`, `IOS_MIN_OS_VERSION`, `ANDROID_MIN_OS_VERSION`, `default_min_os_version`); `NativePluginFeatures`, one plugin's Cargo feature selection for every build kind |
| `bundle_staging`, `ignore` | `stage_native_libraries`, `stage_resources`, `stage_editor_play_native_payload`, `StagedDestinations`; `ACACIA_IGNORE_FILE` (`.acaciaignore`) and `ProjectIgnore`, wrapping `acacia_fs::IgnoreRules` (stopping at project root, skipping `imports/`, `[native_plugins]` crate dirs and unreadable subdirs, never reading `.gitignore` or ignoring root `*.acaprj`/`.acaciaignore`; provides in-memory `filter_registry` and shared `validate_node_references`, governs asset import, editor asset discovery, file watchers, `acacia check`, and `[bundle.resource]` directory staging, while C#/Rust script compilation remains owned by MSBuild/Cargo) |
| `classification` | `tag_reference_changes`, `apply_changes`, `ClassificationError`, `TagMembershipRenameError`: tag renames as checked, reversible file edits (`FileChange` is one file's bytes before and after) |
| `cargo_workspace`, `toolchain` | The workspace and profiles a project owns (`ProjectWorkspaceError`), the engine source root's for the built-in tool apps; editor launch commands, MinGW tool lookup |

## Key types

- `ProjectManifest`: every table of `<project-name>.acaprj`, unknown keys refused;
  `[project].name` is derived from the file stem; `[engine.packages]` is required; bundle paths stay inside the project.
- `BuildFeaturesSection` maps project switches to runtime Cargo features
  per profile; builds add capabilities, hot reload and tracing per profile.
- `ImportCacheRetry`: `[assets] import_cache_retry`, `once` (default) or
  `off`: whether an import clears a stale cache entry and re-imports.
- `PlayPlan`: one `[plans]` table; it serializes without its defaults. A
  `ResolvedInstance` gives its launch values or the first reference with none.
- `DeclaredNativePlugin`: a `[native_plugins]` crate as its manifests
  declare it; in a runtime project, only one that passed `engine_dependencies`.
- `ResolvedNativePlugin`: a `DeclaredNativePlugin` after `cargo metadata` and
  `cargo tree` for one `role`, adding `workspace_root`, `target_directory` and
  `links_script_api` (Play links it into the image, not as a library; see
  `cargo_graph`). `dylib_path` is the one rule for its dev-profile library, a server's
  in its own folder, for `build_runtime_plugins`, Play and the freshness check.
- `ProjectImageBuild`: one Play or inspection image build, with its role's
  build lock and a `SharedBuildDir`; publishes a `ProjectPlayImage` for Play.

## Flow

`build_runtime_plugins` resolves the plugins for one role, then `build_plugin_library` builds each that
does not link the script API, with that role's features, under its own build lock. Script crates go to
`ProjectImageBuild::generate`, which pins `EngineSource` (the engine source they build against, with its
`EngineBuildIdentity`), picks the shared build directory and writes a generated crate whose Play and test
manifests forward `gamepad`, `input-maps` and `node-references` to `acacia-play-child` and
`acacia-runtime`, and whose `main.rs` names the role and its `engine_packages_for_role`. A client links
them through the child's `presentation` and `editor-package-*`; a server has neither, and its
`server_runtime_features` go to `acacia-runtime`. `ProjectImageBuild::command` builds it; `publish` copies
the executable into its digest directory, checks `--emit-script-manifests` and writes `current.json`
last. A client's build ends with
`editor_native::build`, which publishes editor plugins; a server's always publishes an image, with or
without scripts. `acacia-build` and `acacia-test-runner` drive `ProjectImageBuild` too.

## Invariants and decisions

1. A published image is complete or absent. Outputs are written to a pending
   name and renamed; `current.json` is replaced only after compilation and
   metadata succeed and the target, image mode, packages and effective switch
   fingerprint still match; inspection builds never replace it. A role has its
   own fingerprint, `current.json`, `images/` and build lock, the client's in
   `play/`, the server's in `play/server/`; one never touches the other's.
2. An image is addressed by executable digest; new metadata alone is an error.
3. Scripts build only against the engine the editor was compiled from, at
   `acacia_paths::engine_source_root`: `EngineSource::require_current` compares
   identities, and the directory of a dirty tree. Generated crates spell that
   root as the project's crates do: Cargo tells packages apart by its spelling.
4. Engine build units are shared between projects: `SharedBuildDir` keys a
   Cargo build directory by engine, toolchain and target, holds a shared
   lock while in use, and prunes the least recently used directories
   beyond three only when no build holds one. Plugin library builds use it
   in a folder per project: Cargo names workspace members by path.
5. Publishing an image prunes `images/` to the newest two, never removing
   the one `current.json` names or one an `ImageLease` holds
   (`ProjectPlayImage::lease`, which the Play child holds while it runs).
6. Loading an image checks that it belongs to this project, its plugin set,
   its cache directory and an unchanged engine (`PlayImageError::EngineChanged`),
   an editor native image its project and plugin set; a mismatch asks for a
   rebuild instead of loading stale code. Project open never compiles a Play image.
7. Editor plugin libraries are published as immutable snapshots
   by digest; one linking dependencies the loader cannot use is refused first.
8. `apply_changes` checks every file holds the expected bytes first, writes atomically and rolls back on error; reversed changes undo it.
9. Bundle and Play staging share platform filters and destination reservations
   (case-insensitive on Windows and Apple platforms): a collision fails in both.
10. An engine source copy (`engine_snapshot::retain`) holds exactly the files
    Git tracks (without `.git`, every file) as the working tree has them. A
    missing tracked file, or a source or identity that changes while copying,
    fails it.
11. A runtime project's `[native_plugins]` crates of every kind name no
    engine crate but `acacia`: plugins use `acacia::plugin`. `engine_dependencies::check` reads the manifests
    of every path crate reached through normal and build dependencies,
    without Cargo, before any build; dev-dependencies, `acacia-tests`-only
    ones and tool projects are exempt. The refusal names the facade modules and
    features of the crate's public part, or its package's, or says there is none.
12. References alone order a Play plan. Those of a `ResolvedPlan` name other
    instances of the plan and form no cycle, so some order starts them all.

## Dependencies

- `acacia-engine-packages` (package resolution), `acacia-paths` (cache and
  install directories, atomic writes), `acacia-engine-identity`,
  `acacia-process-supervisor` (cancellable processes and lock waits),
  `acacia-file-lock`, `acacia-fs`, `acacia-app` (`LaunchKey`), `acacia-dylib` (library names, importer
  dependency checks), `acacia-asset` (digests, `RuntimeRole`), `acacia-core`,
  `acacia-script-manifest` (Play metadata), `acacia-api-desc` (tag field ids).
- Dependents: `acacia-build`, `acacia-run`, `acacia-cli`, `acacia-test-runner`,
  `acacia-import`, `acacia-import-cli`, `acacia-launcher`, editor crates, dev tools.

## Features

- `benchmarks`: compiles `native_plugins::play_image::benchmarks` for the
  `play_image_reuse` example, run by `play-image-reuse` in `benchmarks.toml`.

## Testing

- `src/tests/` mirrors the modules; tests that build real plugins, images
  or C# projects are `#[ignore]`, run by named steps. `toolchain_support`
  checks which toolchain a build selects, `tests/fixtures/` holds workspace
  fixtures, `src/proofs/classification.rs` Kani proofs of tag renames.
- Steps: `breadth.acacia-project`, `breadth.acacia-project.managed-output-exclusions`
  (`redirected_outputs_exclude_conventional_bin_and_obj_compile_items`),
  `editor.play-image-reuse` and `kani.classification`.

## Entry points

- Library only: `DEFAULT_MATERIAL_UUID`; `build.rs` records `TARGET_TRIPLE`.
