# Acacia architecture

Acacia is a game engine and editor in Rust, with scripts in C# or Rust.
This workspace builds the `acacia` command-line tool; the launcher and the
editor, which are Acacia tool projects themselves; the player every game
ships, on `acacia-runtime` as a desktop executable, an Android or Web
library, an iOS static library or a dedicated server, or on `acacia-boot`
as a no-std host; the import worker and the play child the tools start;
and the C# assemblies scripts compile against.
`AGENTS.md` says how to work here. This file says what the code is, for
everything that spans crates.

## Repository layout

| Path | Holds |
|---|---|
| `crates/` | Every Rust crate; the root `Cargo.toml` lists the members. Also the tool projects `crates/acacia-editor-app` and `crates/acacia-launcher-app` |
| `dotnet/Acacia/` | The C# projects (see "Rust, C ABI and C#") |
| `shaders/` | WGSL shared by the renderer crates; `shaders/public/` holds the `@acacia/` modules project shaders import |
| `samples/` | Project templates listed in `samples/catalog.toml`, used by `acacia new --template` and staged into bundles; each is its own Cargo workspace |
| `bindings/output/` | What `acacia-bindgen` writes for C and Rust: `acacia.h` and the `.rs` files crates `include!` |
| `testdata/` | Inputs shared by several crates and the C# tests: serialization vectors, refused audio documents |
| `containers/` | `fedora/` (the development image; `containers/fedora/run` runs a command in it), `android/` (emulator device), `kde/` (KDE desktop session), `server/` (dedicated-server images), `kubernetes/` (deployment conformance of the server image), `engine` (picks podman or docker) |
| `docs/` | The mdBook API site; `just docs` (`acacia-dev-docs`) generates its pages from the code |
| `.config/` | `just/` (recipes), `just/verify/` (verifier steps), `just/ci/` (shared local CI), `vendor/` (fetch scripts for `local/`), `dev-tools.toml` (tool pins), `deny-player.toml`, `nextest.toml`, `source-caps.tsv`, `mutants-uncounted.tsv` (mutants the mutation score leaves uncounted), `mutants-unlisted.tsv` (compiled sources cargo-mutants never lists, allowed for now), `mutants-samples.tsv` (the shard each package is mutation-tested on) |
| `.agents/skills/` | Agent skills; `AGENTS.md` indexes them |
| `.cargo/config.toml` | sccache as the rustc wrapper, keyed by paths below the worktree root so worktrees share compiled crates; linkers and runners per target; the pkg-config of x86_64 Linux build scripts (`.config/cargo/pkg-config`) |
| Root files | `Cargo.toml` (members, dependency pins, lints, profiles), `justfile`, `benchmarks.toml`, `mutants.toml`, `deny.toml`, `rust-toolchain.toml`, `global.json`, `Directory.Build.props` |

Ignored by Git; `local/` and `worktree/` live only in the main checkout:

| Path | Holds |
|---|---|
| `local/` | Tools pinned in `.config/dev-tools.toml` (`just vendor`: .NET SDK, Chrome for Testing, Node, jq, FFmpeg, ...) an optional `local/check.env` with the machine's check settings, and an optional `local/sysroot` with devel files the host cannot install, shared by worktrees |
| `worktree/` | One worktree per branch |
| `target/` | Cargo output; `target/acacia-dev/` holds check logs and evidence |
| `coverage/` | `just coverage` reports |
| `bin/` | Default output of the `acacia-build` NativeAOT tool (`acacia-scripting-build`) |

## Crate families

Every crate name starts with `acacia`; the rest says what the crate is:

| Name | What it is | Examples |
|---|---|---|
| `acacia-<domain>` | A domain's runtime crate: components, systems, assets, plugin | `acacia-tween`, `acacia-physics2d` |
| `2d`, `3d` | Joined to the domain word, only for a concept that exists in both dimensions; the shared part has no suffix (acacia-api skill) | `acacia-navigation`, `acacia-navigation2d`, `acacia-navigation3d` |
| `-core` | The base a family's other crates build on | `acacia-physics-core`, `acacia-audio-core`, `acacia-scripting-core` |
| `-ffi` | A package's C ABI exports for C# scripts | `acacia-physics3d-ffi`, `acacia-tween-ffi` |
| `-editor` | A package's editor extension, registered with the editor | `acacia-tilemap2d-editor`, `acacia-timeline-editor` |
| `acacia-editor-*` | The editor itself | `acacia-editor-host`, `acacia-editor-protocol` |
| `-import` | A package's importers, run in import workers | `acacia-audio-import`, `acacia-rendering3d-import` |
| `-shader-aot` | Build-tool library declaring a package's shader groups for player bakes | `acacia-rendering-shader-aot`, `acacia-water-shader-aot` |
| `-cdylib` | Builds its parent crate as a library with a stable file name | `acacia-runtime-cdylib` (`acacia_runtime`), `acacia-editor-cdylib` |
| `-derive`, `-macros` | Procedural macros | `acacia-derive`, `acacia-script-rs-derive`, `acacia-input-macros` |
| `-test-support`, `-fixtures` | Helpers and inputs for other crates' tests | `acacia-gpu-test-support`, `acacia-video-fixtures` |
| `-rapier` | Physics backed by Rapier | `acacia-physics-rapier`, `acacia-physics2d-rapier` |
| `-cli` | A subcommand library the `acacia` binary links | `acacia-editor-cli`, `acacia-import-cli` |
| `-app` | A tool project whose crate installs into the runtime as an application plugin | `acacia-editor-app`, `acacia-launcher-app` |
| `acacia-dev-*` | Repository tools behind the `just` recipes, in no product | `acacia-dev-packages`, `acacia-dev-catalog` |
| `acacia` | The facade: the Rust-library surface a game links; its features are package ids | |

Model formats have frontend crates (`acacia-gltf`, `acacia-fbx`,
`acacia-obj`) over the shared `acacia-model-import`. Graphics stack up from
`acacia-rhi` (backend-neutral contracts) and its backends `acacia-rhi-ash`
(Vulkan), `acacia-rhi-metal` and `acacia-rhi-wgpu`, through `acacia-gpu`
and the dimension-neutral `acacia-render`, to `acacia-render2d` and
`acacia-render3d`.

## Packages

Engine features are packages, declared in
`crates/acacia-engine-packages/catalog/packages.toml`, the source of truth
that `acacia-engine-packages` compiles in and resolves. An entry has an
`id`, a `kind` (`required` or `optional`), a `domain` (`core`, `editor`,
`feature`, `tooling`, `build-foundation`, `platform`), `requires`, the
`crates` it owns, its `editor_crates`, and the features each composition
root gets (`runtime_features`, `server_runtime_features`, the
`*_feature_entries`, ...). `acacia-core` is the one required package;
importers such as `acacia-import-gltf` and the agent tooling package
`acacia-agent` are `tooling`; the
`acacia-platform-*` packages are `platform`, over `acacia-platform-build`.
A project enables packages in `<project-name>.acaprj` (`[engine.packages] enabled`),
and resolution adds their `requires`. `managed-sources.toml`, beside it,
assigns every C# source of `Acacia.Engine`, `Acacia.Editor` and the C#
test projects built against them to the packages it needs; code within a
file is guarded by `ACACIA_ENGINE_PACKAGE_*` defines.

Only the composition roots name every package. `just packages sync --write`
generates what they say about packages from the two catalogs:

| Generated | Where |
|---|---|
| Package feature sections | `acacia-runtime`, `acacia-import`, `acacia-editor-manifest`, `acacia-editor-cli`, `acacia-play-child`, `acacia-import-cli`, `acacia-build`, `acacia-run`, `acacia-test-runner`, `acacia-cli`, `acacia-editor-shaders`, `acacia-editor-app`, `acacia`, and `acacia-dev-bundle` (`headed`) |
| Registration of each package's editor crates | `src/package_editors.rs` in `acacia-editor-app`, `acacia-editor-cli` and `acacia-play-child` |
| Registration of each package's `-ffi` crate | `crates/acacia-runtime/src/package_ffi.rs` |
| Linked packages and their shaders | `crates/acacia-render-integration/tests/integration/package_shaders.rs` |
| The C# sources of each package | `dotnet/Acacia/{Engine,Editor}/Acacia.{Engine,Editor}.PackageSources.props`, and a `.PackageSources.props` beside each C# test project |

The editor engine profiles (`core`, `editor-core`, `2d`, `3d`, `headless`,
`full`) are TOML files in `crates/acacia-engine-packages/profiles/editor/`.
Every task that takes `--engine-profile` (`just check`, `plan`, `lint`,
`coverage`, `prove`, `packages plan`, `bundle` and `bench`) runs at `core`
when none is given: `DEFAULT_ENGINE_PROFILE` in `acacia-dev-support`,
which the verifier resolves in `acacia-dev-catalog`'s `resolve_profile`.
A wider profile runs only where it is named; the release install and the
shared CI tier runs name `full`.
The acacia-packages skill covers selectors, scoped builds and contracts.

## Layers and dependency rules

From the bottom: `acacia-core`, `acacia-value`, `acacia-binary`,
`acacia-ecs`, `acacia-app` (`App`, plugins, plugin groups), `acacia-node`
(node files), `acacia-asset` and `acacia-loader`; then each package's
domain crates; then the hosts that compose them: `acacia-runtime`,
`acacia-build`, `acacia-import` and the editor.

| Rule | Held by |
|---|---|
| A package's code lives in the crates it lists. No crate is listed by two packages, except those in `ALLOWED_SHARED_CRATES` | The catalog parser in `crates/acacia-engine-packages/src/catalog.rs` |
| A shared or core crate never names a package. Packages plug into hooks it defines: `APPLICATION_PLUGINS` (`acacia-runtime`), `EditorRegistry` (`acacia-editor-protocol`), `ShaderRegistry` (`acacia-shader-groups`), `UIPackageRegistry` (`acacia-ui-mount`), `InspectionRegistry` (`acacia-inspection`) | acacia-change skill |
| A domain crate keeps no `mod ffi`; its C ABI lives in its `-ffi` crate | acacia-change skill |
| A crate links unconditionally only the packages that own it and their `requires`, and any other package only through an optional dependency | `just packages`: `crate-ownership-closure`, `engine-dependency-model` |
| Nothing reachable from `acacia-runtime` or `acacia` turns on an `authoring`, `*-authoring` or `editor*` feature of a workspace crate. Runtime projects leave authoring out; tool projects (`kind = "tool"`) host it | `just packages`: `edge-feature-purity` |
| A server package combined with `acacia-script-cs` turns on no crate or feature of a package without server features that neither turns on alone | `just packages`: `managed-server-headlessness` |
| `acacia-shader-aot` and the `-shader-aot` crates stay out of every shipped runtime graph | `crates/acacia-shader-aot/tests/integration/runtime_graph.rs` |
| `dimension-2d` and `dimension-3d` features forward only their own dimension; a single-dimension crate never depends on the other; only `acacia`, `acacia-build` and `acacia-editor-manifest` hold both outside a gate | `acacia-dev-policy`, `dependency_contract` |
| The editor app runs no project script in its own process; `acacia-editor-cli` never links `acacia-script-host` | `acacia-dev-policy`, `dependency_contract` |
| The import worker (`acacia-import-worker`) links no `*-shader-aot` compiler crate; Stage 2 compilation lives behind `acacia-import`'s opt-in `shader-compiler` feature | `acacia-dev-policy`, `dependency_contract` |
| The CI tools (`acacia-dev-check`, `acacia-dev-catalog`, `acacia-bench`, ...) link no engine crate | `acacia-dev-policy`, `ci_tools.rs` |
| What a game ships (`acacia`, `acacia-runtime`, `acacia-runtime-cdylib`, all features, no dev-dependencies) passes `.config/deny-player.toml`. FFmpeg (`acacia-video-ffmpeg`) serves only the editor and the importer | `just deps copyleft` |

The root `Cargo.toml` forces `smallvec`'s `union` feature, which changes
the layout of every type holding a `SmallVec`. Left to the graph, wgpu
would turn it on transitively, and a plugin dylib built in its own
workspace without wgpu would disagree with the host that loads it.

## Processes and entry points

| Process | Code | Role |
|---|---|---|
| `acacia` | `acacia-cli` | `new`, `build`, `run`, `import`, `test`, `check`, `doctor`, `pkg`, `list`, `stream` and `mcp`, through `acacia-build`, `acacia-run`, `acacia-import-cli` and `acacia-pkg`; `internal editor-host` and `internal editor` run `acacia-editor-cli`; runs the `Acacia.Project` routes of its table in its own process |
| Player | `acacia-runtime` | Boots a built project: `run_native` or, with `server`, `run_server` |
| Launcher | `crates/acacia-launcher-app`, `acacia-launcher` | The bundle's front door: lists projects and starts the editor |
| Editor | `crates/acacia-editor-app`, `acacia-editor-host`, `acacia-editor` | Editor shell and session; its UI is the Rust-script crate `acacia-editor-ui` in `assets/scripts/rust` |
| Play child | `acacia-play-child` | Links a project's Rust scripts and serves Play to the editor |
| Import worker | `acacia-import-worker` in `acacia-import` | Runs importers for the import pipeline |
| Headless editor | `acacia internal editor-host` (`acacia-editor-cli`) | An editor session with no window, behind the same control socket |
| MCP server | `acacia mcp` (`acacia-cli`, `acacia-editor-mcp`, package `acacia-agent`) | MCP over stdio or HTTP (`rmcp`): runs Project and Launcher routes in its own process as the `acacia` command line does, and hands the rest to the open editor |
| Project tests | `acacia-test-runner`, `acacia-test-host` | `acacia test`: drives test workers inside packaged players |

How they connect:

- `just bundle` builds the launcher and the editor with `acacia-build`'s
  `build_project`, like games; each `-app` crate installs itself into
  `APPLICATION_PLUGINS`. The bundle stages them with the play child, the
  CLI, the import worker, the managed assemblies and the sample templates.
- The launcher spawns the editor for a project with
  `ACACIA_EDITOR_STARTUP_DIR` set and follows the startup snapshot the
  editor keeps there (`startup` in `acacia-editor-protocol`). For
  `Acacia.Launcher.Editor.Start` with `headless`, it runs the CLI as
  `acacia internal editor-host` instead.
- One editor, windowed or headless, has a project open at a time. It
  holds `.acacia/editor/editor.lock` in the project and names itself and
  its control socket in `editor.json` beside it (`editor_lock` in
  `acacia-editor-protocol`), which is how the launcher, the CLI and the
  MCP server find it.
- Play is the `PlayModeBackend` trait of `acacia-editor-play`. Its
  `ipc_backend` sends each call to the play child over a line-framed
  channel (`LineChannel`, `acacia-process-supervisor`); frames come back
  through a shared-memory ring (`frame_ring`, `frame_handles`). The child
  serves the trait with `acacia-editor-runtime`'s `native-play`. A
  project's child image is the same `main` plus its script crates.
- `acacia run` serves a Web bundle from its own process with
  `acacia-web-bundle-server`, on 127.0.0.1. The inspect relay of
  `acacia-run` takes the page's WebSocket as the server's
  `WebBundleRoutes`. `acacia test` serves a Web test image the same way,
  with routes in `acacia-test-runner` that carry the worker's requests and
  answers.
- The import pipeline in `acacia-import` spawns import workers, writes a
  session token on each worker's stdin, reads its `WorkerHello`, then
  exchanges the length-prefixed JSON frames of `acacia-import-protocol`.
  An import is for an `ImportRole`: `editor`, `client` or `server`. When
  `shader-compiler` is enabled, `ImportPipeline::save_state` runs Stage 2
  project shader and material compilation in-process before committing
  each generation.
- On Unix the editor serves a control socket (`control` in
  `acacia-editor-protocol`): one NDJSON request, one NDJSON response.
  `acacia-editor-client` speaks it for the CLI and the MCP server. Both
  ask one router (`router` in `acacia-cli`) where a call runs, by the scope
  of its route: a Project route of a project an editor has open runs there.

`acacia build` compiles a game's player as a generated host crate that
depends on `acacia-runtime` and links the project's native Rust plugins:
the `acacia-runtime` binary on desktop, the `acacia_runtime` cdylib on
Android (in an APK) and Web, and `libacacia_runtime.a` in a generated Xcode
project on iOS. A host profile with `kind = "no-std"` builds on
`acacia-boot` instead (`samples/sample-nostd-minimal`). The player draws
with Metal on macOS, Vulkan (`ash`) on Windows and Linux, and wgpu
elsewhere; tool projects link wgpu beside the native backend.

## Rust, C ABI and C#

C# scripts reach the engine through `extern "C"` exports named
`acacia_<domain>_<operation>` (acacia-api skill). `acacia-ffi-abi` turns
an export's raw arguments into checked values (`In`, `Out`, `slice`,
`utf8`, `HandleTable`). The core exports live in `acacia-scripting-core`
and `acacia-scripting-ffi`; each package's live in its `-ffi` crate.

`acacia-bindgen` reads the TOML descriptors in `crates/acacia-bindgen/api/`
and the other `api/` folders `API_SOURCE_DIRS` lists
(`crates/acacia-bindgen/src/api_sources.rs`). It writes `bindings/output/`
(`acacia.h`, `ffi_types.rs`, `ffi_retain.rs`, ...), the C# bindings in
`dotnet/Acacia/Engine` (`NativeMethods.g.cs`, `Enablement/*.g.cs`,
`Timeline/Generated/`) and `ComponentDescriptorKeys.g.cs` in
`dotnet/Acacia/Shared`. `acacia-runtime` includes `ffi_retain.rs` so every
export stays linked; `just check bindgen` proves the outputs current.
`acacia-api-desc` holds the component descriptors, with stable UUIDv5 ids,
that Rust components, C# scripts, node files, the editor and bindgen share;
`acacia-api-manifest` is their JSON wire format for tooling.

| Project | What it is |
|---|---|
| `Acacia.Engine` | The engine API scripts use (`AcaciaScript`, components, assets); loads its exports from `acacia_runtime` |
| `Acacia.Editor` | The managed editor API: component editors, windows, tools, importers; loads `acacia_editor` (`acacia-editor-cdylib`) |
| `Shared` | Source files compiled into `Acacia.SourceGenerator` and `Acacia.Weaver`, and its lifecycle callback contract into `Acacia.Testing`; no project of its own |
| `Acacia.SourceGenerator` | Roslyn generator emitting script registration, factories, serializers and field metadata |
| `Acacia.Weaver` | IL weaver that makes the native ECS blob a compiled assembly's field store |
| `Acacia.PackageContract` | Checks C# references across package selections (`just packages managed`) |
| `Acacia.Testing` | Test framework for project tests (`[AcaciaTest]`), and `ScriptHarness`, a world that registers the loaded game's scripts and steps them under `dotnet test`; a browser engine has no harness, so `ScriptHarness` is marked unsupported in a browser and a browser build keeps the type with every member throwing `PlatformNotSupportedException` |
| `Acacia.Editor.Testing` | The editor's authoring a `ScriptHarness` test sets its nodes up with (`AddComponent`), apart from `Acacia.Testing`, which game tests reference, and unsupported in a browser as the harness is; no install ships it |

`acacia-script-cs` hosts C#: CoreCLR through hostfxr, with hot reload, or
NativeAOT. Android and iOS always use NativeAOT, desktop dev builds
CoreCLR, desktop release builds CoreCLR unless the project asks for
NativeAOT; Web builds have their own managed pipeline.

Rust scripts are first-class equivalents of C# `AcaciaScript`s:
`acacia-script-rs`, the crate a game links, with `#[script]` and `#[data]`
from `acacia-script-rs-derive`, over the runtime in `acacia-script-host`, in
the same script identity space as C#. They
ride the native plugin vehicle of `acacia-dylib` (`PLUGIN_ABI`,
`crates/acacia-dylib/include/acacia_plugin.h`): linked statically into a
player, or loaded as dylibs (`native-plugin-dylib`), with hot reload in
dev builds.

## Server builds

`acacia build --role server` and `acacia run --role server` build a
dedicated server: `acacia-runtime` with the `server` feature and each enabled
package's `server_runtime_features` in place of its `runtime_features`.
That list is opt-in, so a package that leaves it empty (rendering, window,
input, UI, audio, video, post, particles, ...) adds none of its code to a
server. `dimension-2d` and `dimension-3d` are the exception: a server gets
those its packed nodes or enabled packages need, renderers among them.
Physics, navigation, networking, 3D animation, tweening, behavior,
persistence and both scripting hosts carry server features.

`server` is a Cargo feature many crates declare (`acacia-net`,
`acacia-render`, `acacia-window`, `acacia-audio`, ...) so it can be
forwarded through the graph. `acacia-runtime` forwards it weakly
(`acacia-render?/server`), so it never pulls a render, window or GPU crate
into a headless build. With `server`:

- `acacia-runtime`'s `main` runs `run_server`: `headless_loop` ticks at the
  project's fixed timestep until `AppExit` or a termination signal;
- boot installs `ServerPlugins` from `acacia-app` in place of
  `DefaultPlugins`, and the plugins gated `not(feature = "server")` stay
  out: input, audio, video, images, rendering and gizmos;
- the build imports with `ImportRole::Server` into a `server` folder under
  the target's build folder, leaves the nodes of the client and the
  presentation components (cameras, renderers, lights, UI canvases, audio
  sources, particles, ...) out of every node file it packs
  (`AuthoringComponents::filter_for_role` in `acacia-import`), bakes no
  shader library, stages no client-only settings
  (`PROVIDER_OWNED_SETTINGS` in `acacia-build`), and turns on a native
  plugin's own `server` feature when it declares one;
- the build compiles the game's C# with `ACACIA_SERVER` defined, against
  an engine assembly holding only the managed sources of the server's
  packages. The material and morph binding generators then pass over
  their descriptors, which every other build without
  `acacia-rendering3d` reports as `ACACIA301` and `ACACIA401`. An input
  action map gives only its FixedStep frames, with their codecs, in a
  static class named after the asset, so a `ServerRpc` can take a frame;
  the controls, which read devices through an `InputUser`, stay
  client-only. `InputButtonState` and `InputPose`, which frames hold,
  compile with `acacia-input` or `acacia-networking`.

`containers/server/` packages a release server as a container image;
`containers/kubernetes/conformance` checks its deployment lifecycle.

## Render pass events

A renderer's features draw in the order of the `RenderPassEvent` each one
names (`acacia-render`), then of its order within the event, then of its
id, so equal orders never depend on when a feature was added. A feature is
placed once, when it is added to a renderer, never per frame: one turned
off, or inactive for a frame (`is_active`), keeps its place. A renderer
asset's feature entry may name an `event`, saved by name, and an `order`
that override its feature's own. A feature that names no event draws where
it was added, after the features already there; a renderer asset can only
place one by naming an event. The built-in features, spaced by 100 so
others fit between them:

| Event | Order | Feature | Crate |
|---|---|---|---|
| `BeforeRendering` | 0 | `skinned_mesh_deform` | `acacia-render3d` |
| `BeforeRendering` | 100 | `gpu_cull` | `acacia-render3d` |
| `BeforeRendering` | 200 | `indirect_draw` | `acacia-render3d` |
| `Shadows` | 0 | `shadow` | `acacia-material` |
| `Shadows` | 100 | `terrain_shadow` | `acacia-terrain` |
| `PrePasses` | 0 | `reflection_probes` | `acacia-material` |
| `PrePasses` | 100 | `light_clusters` | `acacia-material` |
| `PrePasses` | 200 | `opaque_compaction` | `acacia-material` |
| `GBuffer` | 0 | `gbuffer` | `acacia-material` |
| `GBuffer` | 100 | `phase1_depth_copy` | `acacia-material` |
| `GBuffer` | 200 | `hiz_build` | `acacia-post` |
| `GBuffer` | 300 | `gbuffer_phase2` | `acacia-material` |
| `GBuffer` | 400 | `depth_normal_prepass` | `acacia-material` |
| `GBuffer` | 500 | `terrain_gbuffer` | `acacia-terrain` |
| `AfterGBuffer` | 0 | `depth_copy` | `acacia-post` |
| `AfterGBuffer` | 100 | `decal` | `acacia-material` |
| `AfterGBuffer` | 200 | `ssao` | `acacia-post` |
| `AfterGBuffer` | 300 | `contact_shadow` | `acacia-material` |
| `AfterGBuffer` | 400 | `ssr` | `acacia-post` |
| `DeferredLights` | 0 | `deferred_lighting` | `acacia-material` |
| `DeferredLights` | 100 | `subsurface` | `acacia-material` |
| `Opaques` | 0 | `opaque` | `acacia-material` |
| `Opaques` | 100 | `forward_opaque_pbr` | `acacia-material` |
| `Opaques` | 200 | `forward_hiz_build` | `acacia-material` |
| `Opaques` | 300 | `terrain_forward` | `acacia-terrain` |
| `AfterOpaques` | 0 | `object_motion` | `acacia-material` |
| `AfterOpaques` | 100 | `volumetric` | `acacia-post` |
| `Skybox` | 0 | `sky` | `acacia-material` |
| `Transparents` | 0 | `scene_color_copy` | `acacia-material` |
| `Transparents` | 100 | `forward_transmissive` | `acacia-material` |
| `Transparents` | 200 | `water` | `acacia-water` |
| `Transparents` | 300 | `transparent` | `acacia-material` |
| `AfterTransparents` | 0 | `depth_of_field` | `acacia-post` |
| `AfterTransparents` | 100 | `world_sprites`; `sprites` of a 2D-only chain drawn into `hdr` | `acacia-render2d` |
| `AfterTransparents` | 200 | `ssr_scene_history` | `acacia-post` |
| `AfterTransparents` | 300 | `exposure` | `acacia-post` |
| `AfterTransparents` | 400 | `immediate_depth` | `acacia-render` |
| `AfterTransparents` | 500 | `line_ribbon` | `acacia-line` |
| `PostProcessing` | 0 | `temporal_anti_aliasing` | `acacia-post` |
| `PostProcessing` | 100 | `motion_blur` | `acacia-post` |
| `PostProcessing` | 200 | `bloom` | `acacia-post` |
| `PostProcessing` | 300 | `color_grading` | `acacia-post` |
| `PostProcessing` | 400 | `sprites` of a `Camera2D` layer drawn into `hdr` | `acacia-render2d` |
| `PostProcessing` | 500 | `tonemap` | `acacia-post` |
| `AfterPostProcessing` | 0 | `light2d::shadow`; `sprites` drawn into any other target | `acacia-light2d`, `acacia-render2d` |
| `AfterPostProcessing` | 100 | `light2d` | `acacia-light2d` |
| `UI` | 0 | `ui_world_space` | `acacia-ui-paint` |
| `UI` | 100 | `ui_screen_camera` | `acacia-ui-paint` |
| `UI` | 200 | `ui_overlay` | `acacia-ui-paint` |
| `AfterUI` | 0 | `anti_aliasing` | `acacia-post` |
| `Composite` | 0 | `composite` | `acacia-post` |
| `AfterComposite` | 0 | `selection_outline` | `acacia-render` |
| `AfterComposite` | 100 | `immediate_overlay` | `acacia-render` |
| `AfterComposite` | 200 | `terrain_debug_lod` | `acacia-terrain` |
| `AfterComposite` | 300 | `vfx_billboard` | `acacia-vfx` |
| `AfterRendering` | 0-200 | `ui_world_space`, `ui_screen_camera`, `ui_overlay` drawn on the frame, at 0, 100, 200 | `acacia-ui-paint` |

`sprites` draws where its layer and target put it: a 2D-only chain's into
`hdr` with the scene, a `Camera2D` layer's into `hdr` just before the tone
map, and any other over the tone-mapped image. The UI features draw at `UI` into an intermediate target, ahead of
the anti-aliasing and the composite, and at `AfterRendering` on the frame.

## Shaders

Engine WGSL lives in `shaders/` (`common/`, `pbr/`, `light/`, `post/`,
`sky/`, `vfx/`, `ui/`, ...) and in the `src/shaders/` folders of
`acacia-render2d`, `acacia-terrain`, `acacia-terrain2d` and `acacia-tilemap`. Renderer crates
mirror what they embed into `OUT_DIR` from `build.rs` through
`acacia-wgsl-minify`, which keeps line counts so naga's spans stay right,
and `include_str!` the copies.

Each crate with authored WGSL declares its shaders as `ShaderVariantSet`s
(`acacia-shader`, which also holds composition, the preprocessor, the
shader graph compiler and the runtime `ShaderLibrary`). A package's
`-shader-aot` crate registers its `ShaderGroup`s, each naming the packages
it needs, into a `ShaderRegistry` (`acacia-shader-groups`).
`acacia-shader-aot` selects the groups of the enabled packages,
naga-validates them and builds a shader library holding an artifact per
backend: Metal, Vulkan SPIR-V, wgpu WGSL. `acacia-build` bakes a player's
library with the project's own `.wgsl` assets, which may import the
`@acacia/` modules in `shaders/public/`; `acacia-editor-shaders` bakes the
editor's at build time.

A sample or derivative that needs implicit derivatives (`textureSample`,
`fwidth`) runs in uniform control flow, never inside a branch that differs
between pixels or instances. The values are undefined there and Chrome
refuses the module, while naga accepts it. Code in such a branch takes its
derivatives before it, or samples a level it names.
`web.shader-corpus` compiles every engine variant a web game can use in
Chrome, and `managed_web_project` in `acacia-test-runner` fails on any module
the browser refuses as a 3D player starts.

## Tests and checks

- Unit tests sit in `src/tests/`, mirroring the module tree, attached with
  `#[cfg(test)] #[path = "tests/..."] mod tests;`. Integration tests are
  `tests/integration/main.rs`. C# tests are the `Tests/` projects under
  `dotnet/Acacia/`.
- Verifier steps are recipes in `.config/just/verify/<area>.just`, each
  with `[group("<tier>")]` and `[metadata("id=<step id>", "timeout=...",
  "host=<gate>")]`. `acacia-dev-catalog` holds the step catalog and checks
  it against the Cargo inventory; `just check` and `just plan` run and
  list the steps.
- `acacia-dev-policy` holds the policy tests: source ratchets, dependency
  contracts, warning settings and the step runner.
- `acacia-dev-formal` lists the Kani harnesses and Miri packages;
  `mutants.toml` configures cargo-mutants.
- `benchmarks.toml` registers every benchmark; `acacia-bench` runs them.

The skills under `.agents/skills/` say how to run each: acacia-check,
acacia-packages, acacia-prove, acacia-coverage and acacia-bench, with
acacia-verify for which checks a change needs.

## Crate docs

Every crate has its own `ARCHITECTURE.md` beside its `Cargo.toml`. It maps
that crate: its modules, its types and how they fit together. Read it
before editing the crate; this file covers only what spans crates.
