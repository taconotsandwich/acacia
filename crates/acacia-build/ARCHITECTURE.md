# acacia-build

The player build behind `acacia build`: imports and packs a project's content,
compiles its scripts and shaders, compiles a runtime host with only the engine
packages the project enables, and stages and bundles the player for a target.

Package: none. Zone: tooling.

## Responsibilities

- Owns the build from an authored project to a bundle: package resolution,
  import, node and content-group packing, the shader library, C# and native
  script compilation, the runtime host compile, staging and per-platform
  bundling, client or dedicated server (`RuntimeRole`).
- Owns the target vocabulary its callers share (`TargetPlatform`,
  `BuildProfile`, `ManagedHostMode`, `ResolvedBuildTarget`) and the bundle
  formats: a signed macOS `.app`, Windows and Linux folders, an Android Gradle
  project, an iOS Xcode project, a Web bundle, a bare-metal host.
- Owns `validate_dlc` (a DLC catalog against its base). App-host project tests
  compile scripts into the editor's script output directory.
- Reads no user override from the environment: entry points read `EnvOverrides`
  (`ACACIA_CODESIGN_IDENTITY`, `ACACIA_NOTARIZE_PROFILE`, `ACACIA_BUILD_FRAME_TIMING`).

## Layout

| Module | Responsibility |
|---|---|
| `build` | `BuildOptions`, `cmd_build`, `cmd_build_with_options`, `build_project` (each returns the product's `BuildPaths`), `build_project_report_outcome` (an editor-protocol `BuildReport`, whose profile id carries the role, whose `executable_path` names the bundle executable and whose result is `Cancelled` when `BuildOptions::cancellation` ended the build, and the paths), and the step order |
| `clean` | `clean_products` and `CleanSelector`: remove the products and caches of a role, target and profile (all of them by default; the editor output, the caches shared across products and any other folder stay) |
| `paths` | `BuildPaths`: the one owner of every product, cache, bundle and staging path of a build (product and cache directories, the `linked` directory and executable, the bundle directory, entry and executable, MSBuild roots, runtime and managed staging directories); steps, bundlers, `acacia-run` and tools ask it and never build or parse a product path themselves |
| `context`, `profile_options`, `host_config`, `window_config`, `release_profile`, `scripting_package` | `BuildContext`, with its role's runtime package set computed once (`acacia_engine_packages::engine_packages_for_role`, from the catalog's per-role runtime features), which every step asks through `runtime_includes` whether a package ships in the product; the checks that run before any work: host profile, window features, release `build-std` settings, the C# scripting package against the sources present |
| `assets`, `import_lifetime`, `stale_outputs`, `authoring_registry`, `node_validation`, `node_capabilities`, `zone_validation`, `terrain_validation`, `packages`, `package_dependencies`, `shader_validation`, `particle_validation`, `package_shaders` | Project packages through `acacia-pkg` (install, `packages.lock`, local overrides); import through the project import service (honoring `.acaciaignore`), with each UI document, particle effect and model skin it wrote decoded and, where that fails, imported once more from source; package asset merge, node packing with descriptor-id component keys against `acacia_import::authoring_components` (skipping ignored worlds and refusing ignored startup worlds, instances, or asset references with `.acaciaignore` diagnostics), the ECS registration of every package component (`authoring_registry`) and runtime-equivalent component decoding (`NodeComponentValidator`), capabilities derived from packed nodes (`PackedNodeCapabilities`, with the dimensions of the nodes in worlds and content groups), zone profile validation, and 3D terrain tile validation (`terrain_validation`, requiring every tile listed by a packed `TerrainData` to be packed as `acacia.terrain.tiledata` in the terrain's own content group or an `always_loaded` group); `shaders.acsl` merged from engine registries and Stage 2 compiled project shaders (`collect_project_material_inputs`, read-only on the import store and failing when Stage 2 outputs are missing or stale); the pass tags of the baked material shaders, each tag a renderer skips a warning in the build report (`material_pass_tag_diagnostics`); particle effects and the emitters that play them |
| `managed`, `managed_*`, `sdk_prepare`, `dotnet_command`, `dotnet_output`, `web_managed`, `web_bridge`, `web_boot`, `browser_wasm`, `browser_publish` | C#: IL weaver (from `acacia_paths::ManagedToolSource`; only a checkout builds it), `Acacia.Sdk` on-demand engine preparation (`ACACIA_ENGINE_DIR`'s prebuilt assemblies; otherwise the engine source compiled into the engine output root with the role's and package set's defines, the engine its player or editor script build compiles), editor and project test assemblies from `ManagedToolSource` (only a checkout or a browser build builds them, with the settings of the engine they compile against), and for a test assembly the engine library built for tests that an install or `ACACIA_ENGINE_DIR` ships (`test-runtime.txt`; a checkout ships none), the package and `ACACIA_SERVER` defines of every managed build and of `prepare_sdk` from `acacia_engine_packages::managed_build_defines`, which the editor's script build uses too, CoreCLR or NativeAOT, browser-wasm published into an MSBuild cache of its own build and staged from the entry project's folder in it (its `browser-wasm` folders are removed unless the `browser-publish.toml` receipt of the last finished publish names the same arguments, .NET SDK, engine, compiled Rust web bridge object and JS library, `Acacia.Sdk` package, test API, project files, libraries and data file names; the C# sources are left to MSBuild), script metadata from the entry build's assembly list (`acacia_scripting_build::read_metadata_assembly_list`), output roots; `managed_importers`, the import service a build's import step and a standalone import open (`open_import_service`, a dev build of the import target's platform and role once the project's packages resolve), which hosts the project's managed importers only when a strict import's settings bind a source no engine or native importer can import (a no_std build tolerates unbound importers and hosts none): the editor flavour of the project's scripts with the client's package defines, whatever the role, built into a folder and assembly list of the build's own against the whole engine's editor build and the managed tool source's `Acacia.Editor` (a filtered one carries the importer API only with rendering and UI), which the import worker hosts them through, each assembly pinned to its digest (`acacia_import::pin_managed_importers`) |
| `native_build`, `native_plugins`, `project_play`, `cargo_graph` | `[build.native.<id>]` project steps (`step_run_native_build_steps`); native plugins built as dylibs in the target directory `acacia-project` resolved for the crate and staged into the data directory or handed to the host graph (release, no-std, Rust scripts); script inspection; generated host graph checks (`GeneratedHostPolicy`, `DylibPluginMode::for_build`); engine checkout mismatch checks |
| `runtime`, `embedded_host`, `no_std_host`, `runtime_cache`, `runtime_toolchain`, `release_paths`, `cargo_jobs`, `gamepad` | The runtime compile: the generated host crate (linking `$ORIGIN/../lib` on Linux for `ProjectKind::Tool`, and `native-dialogs` only for desktop client builds with `acacia-window`; `project-tests` entries install `ProcessCountingAllocator`, or record why not when a plugin crate has its own allocator), its cargo features, cross toolchains, path remapping, the `runtime-build.toml` receipt |
| `content_groups`, `content_group_assets`, `content_group_format`, `content_image`, `role_nodes`, `runtime_manifest` | Content groups packing published import outputs from an in-memory `.acaciaignore`-filtered registry (omitting ignored, editor-only and `is_build_only` assets, the types `acacia_engine_packages::RoleAssetTypes` finds outside the role and the edges it says the role does without, and failing a type whose every owner is disabled and any other edge to a type outside the role; a server also leaves out an asset of a type its nodes drop, such as a mesh, that no other packed asset asks for by a dependency or by a reference its published import output records (`ManifestOutput::references`, what the `AssetRef` fields of a data asset hold; such a reference keeps a registered asset packed and adds no catalog dependency, and an id no registry entry has is skipped), and a node file (`role_nodes`) leaves out the nodes and components of the other role and the components of packages outside the role's set; nodes otherwise ship once their components pass the enabled-package and decode checks) and `catalog.bin`; `runtime.bin`, which lists the role's runtime package set, the launch values of `[launch]` and the camera renderers baked against the feature descriptors the role's render packages register (`render_features`; each feature a WebGPU device cannot draw a warning in the build report), and the staged project settings, without the `persistence` and `testing` files only authoring tools read (`acacia_app::settings::is_authoring_only_settings`) |
| `runtime_stage`, `wasm`, `bundle_step`, `bundle`, `web_bundle`, `size_report`, `progress` | `step_link`: copies runtime, scripts and data into the build's `linked` directory; `wasm-bindgen` for Web; dispatch to a bundler (`bundle_macos` with signing, `bundle_windows`, `bundle_linux`, `bundle_android`, `bundle_ios`, `bundle_bare`, `assemble_mobile_application`), the Web bundle, the optional size report, stage timings and the cancellation check before each stage (a set flag also stops the running process, import or shader bake; content-group packing and the Linux, mobile, bare and Web bundlers finish their stage first) |
| `platform`, `player_testing`, `dlc`, `error`, `env_overrides` | `TargetPlatform`, `BuildProfile`, `ManagedHostMode`, `ResolvedBuildTarget`, managed host resolution; `build_packaged_project_tests`, a project-tests player; `validate_dlc`; `BuildError` and its per-area typed error modules; `EnvOverrides` |

## Key types

- `BuildContext`: one build's state: the loaded `ProjectManifest`, resolved
  engine packages, target, profile, role, host selection, the `BuildPaths` of
  the product and the asset directories, the engine source and output roots and
  managed tool source (`acacia-paths`) every step reads, and what earlier steps
  hand to later ones (plugin outputs, script reference fields, zone schemas, the
  one `ProjectSettingsSelection` that `runtime.bin`, staging and input
  validation read). A build writes under the project's `builds/<role>/<target
  token>/<profile>`: the role is `client` or `server`, the token is the target's
  package token (`bare-` and the host profile for `bare`), the profile is `dev`
  or `release`. Test-host builds use `builds/tests/<target token>/<profile>`.
  Per-build caches mirror that segment under `caches/builds`; the content-keyed
  caches (native, plugins, scripts, play, tools) stay at the `caches/builds`
  root, shared by every product.
- `BuildOptions`: what a caller may change without editing the project: host
  profile, managed mode, AOT, startup node, bundle directory, import worker and
  cache retry, size report, runtime-only plugin features, cancellation flag.
- `BuildPaths`: the paths of one build. Bundlers take it with the
  `ProjectManifest`; a test-host build (`player_testing`, `managed_testing`)
  swaps it through `BuildContext::use_test_host`.
- `TargetPlatform`: the build targets, `windows` to `bare`, with Rust triple,
  package token and server support.

## Flow

`build_project_outcome` rejects server builds for targets without server support, opens the import store,
creates the `BuildContext`, and in `accept_request` validates host, window, release and managed-mode settings,
the platform package and the scripting package, so a refused build writes nothing. It then holds the product's
`build.lock` in its cache folder until the build ends: every build of a product stages and bundles into the same
folders, so they run one at a time, as the builds of the tests product do (`build_packaged_project_tests`).
`build_context_outcome` runs `BuildStage` in order, timing each: resolve packages, import assets, merge package
assets, validate project data (audio buses and input maps, read from the one settings selection), run native
build steps, compile scripts, compile shaders, build native plugins, write `runtime.bin`, stage project
settings, pack nodes (and check emitters), pack content groups, write `catalog.bin`, compile the runtime, stage
the player (`step_link`), bundle (with native build step outputs), and optionally measure the bundle. The import
service shuts down after node packing.

## Invariants and decisions

1. A build tool refuses a project that enables a package it was not compiled
   with: `build.rs` records its packages with `emit_compiled_packages`, and
   `BuildContext` checks them with `first_uncompiled_package` before any work.
2. Every std runtime compiles through one generated `acacia-runtime-host` crate (`embedded_host`) on `acacia-runtime`
   without default features. Embedded plugins join that graph so the engine links once: the host spells the engine
   path as they do, since Cargo tells packages apart by it, and a plugin on another checkout fails
   `validate_generated_host_graph`. Host graphs are judged without proc-macros against `GeneratedHostPolicy`: only a
   dev build that reloads plugin libraries admits `hot-reload`. The host starts from the engine source's `Cargo.lock`,
   written as a fresh file Cargo may update.
3. Dev and release share the `BuildFeaturesSection` mapping, checking or deriving `node_references` from
   `PackedNodeCapabilities`; the package set and `catalog.bin` select features and decoders. A std host of either
   role gets `dimension-2d` or `dimension-3d` when a packed node or an enabled package needs it
   (`dimension_cargo_features`), so a server simulates the worlds of a renderer it leaves out. Dev adds tooling
   and can reload plugins; release applies the log ceiling.
4. Packed nodes store descriptor-id component keys. World packing rewrites authored names through
   `acacia_import::authoring_components`; imported nodes arrive in that form from the node importer and are not
   rewritten again. `node_validation` gates both on enabled packages and decodes every component through the runtime's
   registry and codecs.
5. The runtime build receipt is written only if the engine identity is
   unchanged since the build started (`require_unchanged`).
6. Release builds remap home, cargo, engine and project paths (`release_paths`). `wasm-bindgen` runs at the version in
   the engine source's `Cargo.lock`. The size report never fails a build.
7. A managed engine build passes the `EngineBuildSettings` root in the engine output root as
   `AcaciaDotnetOutputRoot` and holds its `.lock` (`DotnetOutput`); no output root fails it (`BuildError::Paths`).
   Metadata extraction with a checkout's weaver holds the whole engine's, where that weaver lies.
8. App-host test builds and managed importer builds compile project scripts with the editor-flavor settings and
   reference `Acacia.Editor.dll`. Test builds' assembly list and weaver outputs use the editor paths from `acacia-paths`.
9. A settings file stages only if `acacia_engine_packages::engine_packages_read_settings` says the role's packages read it.
10. Every script build first calls `prepare_sdk_dotnet`, whose `DotnetSdk::with_project_acacia_sdk_source` keeps the
    project's generated `NuGet.Config`; a `NuGet.Config` the user wrote is left as it is and printed once as a warning.

## Dependencies

- Project and packages: `acacia-project`, `acacia-pkg`, `acacia-paths`,
  `acacia-engine-packages` (also a build-dependency), `acacia-fs`,
  `acacia-file-lock`, `acacia-process-supervisor`, `acacia-engine-identity`.
- Content: `acacia-import`, `acacia-asset`, `acacia-loader`, `acacia-node`,
  `acacia-binary`, `acacia-spline`, `acacia-zone`; package crates behind their package
  features, for descriptor schemas, render feature descriptors and validation; `-shader-aot` crates.
- Scripting: `acacia-scripting-build`, `acacia-script-manifest`,
  `acacia-script-fields`, `acacia-script-host`, `acacia-bindgen`;
  `acacia-editor-protocol` for `BuildReport` and stage timings.
- Dependents: `acacia-cli`, `acacia-run`, `acacia-test-runner`,
  `acacia-dev-bundle`, `acacia-dev-fixtures`.

## Features

- One feature per engine package, all on by default and generated by `just
  packages sync --write`. Each forwards to `acacia-import` and turns on the
  crates the package needs: `acacia-rendering` adds the shader library and
  `package_shaders`, the particle features the emitter check, `acacia-input` the
  input asset check.

## Testing

- `src/tests/` mirrors the modules; `src/tests/build` builds fixture projects
  end to end (NativeAOT, no-std, embedded Rust, Web) through the import worker
  staged beside the test (`fixture_import_worker_path`).
- Steps: `breadth.acacia-build` (needs node and the sibling import worker);
  `breadth.acacia-build.nativeaot` (one ignored test by its exact name);
  `breadth.acacia-build.tileset3d` (`role_tileset3d::`, left out of a profile
  without its four packages); `fast.build-tests` after `import.build-libtest-worker`;
  `release.build-target-profile-contracts` (`platform::tests::`);
  `release.desktop-bundle-contracts` (`bundle::tests::test_bundle_`).

## Entry points

- `cmd_build`, `cmd_build_with_options`, `build_project`, `prepare_sdk`,
  `open_import_service`, `validate_dlc`, `NodeComponentValidator`,
  `build_project_report_outcome` (`acacia-cli`, `acacia-run`); `build_packaged_project_tests`,
  `compile_managed_project_tests`, `BuildProgress`, `BuildStage`, `BuildStageError` (`acacia-test-runner`).
