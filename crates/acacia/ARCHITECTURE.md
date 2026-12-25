# acacia

The one engine crate a game's Rust scripts and native plugins name, audio processor plugins aside, which name the
dependency-free `acacia-audio-plugin-api`: its modules are made of engine crates' `script` modules, one module per
`Acacia.Engine` namespace past the core tier, with every optional subsystem behind a feature named by its engine
package id, and `editor` the API of importer and editor plugins.

Package: none. Zone: runtime.

## Responsibilities

- Re-exports engine crates' `script` modules: the core tier every game links, one crate's `script` per module, the
  optional tier its features select, one module per `Acacia.Engine` namespace, and `acacia-script-rs`'s `script` with
  the `script` feature; a game names one dependency, not one per crate, and reaches only the script API.
- Links the script API only for a crate that turns on `script`: a plugin that names `acacia` without it, such as one
  that only exports C functions through `plugin` or an importer or editor plugin, loads as a library in Play and
  player builds.
- Gives importer and editor plugins their API in `editor`, one submodule per `Acacia.Editor` namespace, so no plugin
  kind but audio processors names an engine crate other than `acacia`.
- Uses the engine package ids as feature names, the same ids a C# game lists in `acacia.toml`.
- Builds as `no_std` with `alloc` when `std` is off.
- Carries the hidden `__private` module the engine's macros expand through in a game: `script` (`script`), `editor`
  (`editor`), `input` (`acacia-input`), `net` (`acacia-networking`), `plugin` (`editor-assets`, the native
  importer ABI), `testing` (`test-harness`) and `zone` (`std`).
- Holds no code of its own: no engine logic and no `unsafe` code (`forbid(unsafe_code)`).
- Must not turn on a tooling feature on any dependency edge it reaches (`edge-feature-purity`).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The core tier modules, `script`, `testing`, `__private`, `editor` and one module per namespace: `pub use <crate>::script as <module>` for a crate that holds the namespace alone, a per-dimension submodule of a crate's `script`, or a `pub mod` that lists items of several script modules by name |
| `tests/integration/` | The integration binary: `tween_targets` and the `rust_facade` probes |

## Key types

- `script`: the script API (`#[script]`, `ScriptCtx`, the callbacks, `AssetHandle`, ...) with `script`;
  `testing` (`acacia-test`'s `script`): `#[acacia_test]` and the SDK its cases use, and `ScriptHarness`, the world a
  game's `cargo test` drives its scripts in, with `test-harness`.
- Core tier modules: `app`, `core`, `curves`, `ecs`, `loader`, `node`, `tree` and `plugin` (`acacia-dylib`'s
  `export_plugin!`, `PluginHost` and, with `editor-assets`, `#[asset_importer]` over the native importer ABI). Curves
  (`Curve`, `Ease`, `FloatCurve`, ...) and splines (`Spline2D`, ...) are only in `curves`, as C# `Acacia.Engine.Curves`.
- `mathematics`: the `Acacia.Engine.Mathematics` items of `acacia-core`'s script module, `Uuid`, and the `glam`
  types with a C# counterpart or in a script signature, and `EulerRot` for `Quat`'s Euler conversions. `zones`:
  `acacia-zone`'s script module, on with `std`, which the crate needs; C# gates Zones on the core.
- Optional modules take the names of their C# namespaces, not of their crates: `networking` is `acacia-net`,
  `tweening` `acacia-tween`, `lighting2d` and `lighting3d` `acacia-light2d` and `acacia-light3d`, `environments`
  `acacia-environment`, `http` `acacia-http-server`, `particles` `acacia-vfx` (on either particle feature).
  `tilemap2d` and `tilemap3d`, `terrain2d` and `terrain3d` are the per-dimension submodules of the `acacia-tilemap`
  and `acacia-terrain` script modules, each on with its own package.
- Modules listing items by name per C# namespace: `animation` (`acacia-core`'s `Playback*` and `acacia-animation-core`'s shared graph, tag, checkpoint, bone, root-motion and ragdoll items; either animation package),
  `compute` (`acacia-compute`'s `ComputeShader`/`ComputeBuffer`/`AsyncGpuReadback`, `Shader`, `ComputeBufferType`, `GpuReadbackRequest`), `physics` (`BodyType`, `CombineMode`, `PhysicsEventPhase`, `CollisionFilter`,
  `CollisionSettings`; either physics package), `post` (its 3D overrides with `acacia-rendering3d`), `rendering`
  (camera, `CameraRenderOverrides`, `CullingParams`, `CullingResults`, `RenderPipelineEvents`/`RenderPipelineEvent`/`RenderPipelineEventKind`, sort, texture (`Texture`, `TextureRef`, `TextureKind`, `RenderTextureAsset`), `Font`, `TextRenderer`, `ColorSpace`, `RenderLayerMask`, `RenderLayerSettings`, `TextureWrapMode`, `RenderPassEvent`, `MaterialPassTag`,
  `AcaciaRenderPipeline`, `AcaciaRenderPipelineFrame`, script feature passes), `rendering3d` (`acacia-render3d`, `acacia-material`, `acacia-mesh`, `acacia-line`, the 3D
  settings of `acacia-render` and `acacia-post`, `FilterMode`, `SkinInfluence`, `SkinInfluences`, `SkinInfluencesError`, `MaterialId`, `ProjectionType`), `persistence` (save types,
  `Options`, `OptionsType`, `SaveSystem` with `script`) and `window` (`acacia-window`, `acacia-window-script`'s `Window`,
  `WindowMode`, `PresentMode`, `CursorLockMode`). `app`, `core`, `ecs` and `script` stay whole and keep what they share with these.
- `editor`, on with `editor-assets` or `editor`: the `Acacia.Editor` API, one submodule per C# namespace with twins.
  `editor` holds `EditorEvents`, `EditorGui` and `EditorLighting`; `assets` the importer API of `acacia-asset`'s
  script module (`Importer`, `ImporterMetadata`, `invoke_importer`, ...) with `editor-assets` and `AssetPostprocessor`
  with `editor`; `authoring`, `build`, `graphs`, `inspection`, `persistence`, `routes`, `settings`, `viewports` and
  `windows` the rest of `acacia-editor-rs`'s script module, with `editor`.
- Packages with no script items (`acacia-cameras`, `acacia-timeline`) have a feature but no module.

## Invariants and decisions

1. The package features and their `dep:` entries are generated by `just packages sync --write` from each package's
   `facade_features` and `facade_feature_entries` in `crates/acacia-engine-packages/catalog/packages.toml`. `default`,
   `std`, `script`, `test-harness`, `editor-assets`, `editor`, `dimension-2d`, `dimension-3d` and the `audio-*`
   features are hand-managed, under `acacia-runtime`'s names where it has them; the 2D and 3D packages' entries name
   the dimension features.
2. The core tier names no codec on `acacia-loader`: `acacia-runtime`'s `content-lz4` and `content-zstd` pick the one
   decoder a build packs with, and a codec named here would add it to every facade game.
3. `acacia-input` comes with default features off but `action-maps`, which `input::controls` needs, so the gamepad
   provider is chosen where the game compiles; native-plugin scripts use the provider-agnostic input API.
4. Every linked crate has a module here. `acacia-asset` is a core tier dependency for `editor::assets`
   alone, which only `editor-assets` turns on: `acacia-loader` links it into every game anyway, and an optional
   dependency would put an optional facade package in the core closure. A crate the runtime switches features of,
   such as the window backend, is not named here: its defaults would turn on what a project turned off.
5. `tween_targets` compiles through the facade because tests of `acacia-tween` alone cannot see a missing feature
   forwarding edge.
6. A module re-exports `script` modules or their items and nothing else, `glam` and `uuid` aside: what
   a game needs from a crate goes into that crate's `script` module, so the twin check sees it. Past the core tier a
   module is one `Acacia.Engine` namespace, missing twins aside; one fed by several crates or by part of one lists its
   items by name, never by glob, and lists every item of a script module it draws from that no module re-exports
   whole (`rust.facade-script-items` in `acacia-dev-policy`). `editor` re-exports only items of script modules, each
   by name.
7. `acacia-script-rs` is optional and only `script` turns it on; every other feature names it weakly, and a package's
   feature forwards each script feature its runtime feature turns on (`acacia-script-rs?/ui`). The native plugin build
   links a plugin statically when the plugin itself turns `script` on; without it a plugin loads as one naming
   `acacia-dylib` alone. `editor` reaches `acacia-script-rs` through `acacia-editor-rs`, linking no script API.
8. `editor-assets` turns on `acacia-asset`'s `authoring` and `acacia-dylib`'s `native-importer` and not
   `acacia-editor-rs`, so an importer plugin links no editor code; `editor` turns on `acacia-editor-rs` with its
   default `plugin` and `graph` features.

## Dependencies

- Core tier: `acacia-app`, `acacia-asset`, `acacia-core`, `acacia-curve`, `acacia-dylib`, `acacia-ecs`,
  `acacia-loader`, `acacia-node`, `acacia-spline`, `acacia-tree` (all with default features off), `glam`, `uuid`.
- Optional tier: one crate per `dep:` a package's facade entries turn on; `acacia-script-rs` (`plugin`) under
  `script`; `acacia-editor-rs` under `editor`; `acacia-zone` under `std`.
- `edge-feature-purity` checks `acacia` as one of the two `GAME_LINKABLE_ROOTS`, with `acacia-runtime`.
- Dependents: none.

## Features

- `default`: the windowed 3D game, `std`, `acacia-input`, `acacia-window` and `acacia-rendering3d`.
- `std`: the core tier's standard-library features and `acacia-zone` for `zones`, and nothing else: a dimension on in
  a game's plugin and off in the host would give the two images different transform types.
- `script`: `acacia-script-rs` and the `script` module, the script API a crate needs to declare scripts, and the
  `native-scripts` of `acacia-spline` and of every optional crate with Rust script calls (the animation, behavior,
  particles, physics and terrain crates) when its package is on. A plugin that turns it on links the script API:
  Play and player builds link it statically, and a player build needs the Rust Scripting package.
- `test-harness`: `std`, `script` and `acacia-test` with `native` for `testing`; a game turns it on in its
  `[dev-dependencies]` and its `acacia-tests` feature alone, so no player build carries it.
- `editor-assets`: `std`, `acacia-asset`'s `authoring` for the importer API in `editor::assets`, and `acacia-dylib`'s
  `native-importer` for `#[asset_importer]` in `plugin` and the native importer ABI it expands to.
- `editor`: `std` and the editor API in `editor` and its submodules.
- `dimension-2d`, `dimension-3d`: that dimension's script API in the core tier, in `acacia-script-rs` when `script`
  is on, and in every linked optional crate.
- `audio-wav`, `audio-vorbis`, `audio-flac`, `audio-mp3`, `audio-opus`, `audio-qoa`, `audio-analysis`: the
  `acacia-audio` codec and analysis features, when `acacia-audio` is on.
- Package id features (`acacia-audio`, `acacia-physics3d`, ...): each turns on its crates, their module and its
  feature edges on other subsystems.
- `profiler`: turns on `std` and the profiler features of `acacia-app`, `acacia-ecs`, and `acacia-script-rs`
  (`script::Profiler`), `acacia-render` and `acacia-tween` when present.

## Testing

- `tests/integration/main.rs` gates each module on the features it needs: `tween_targets` holds
  `subsystem_packages_expose_their_tween_targets`; `rust_facade` (ignored, driving `tests/fixtures/rust_facade`)
  builds and runs isolated standalone crates against `acacia` to verify core/default/dimension/surface closures, each
  probe naming one script item per module. The core probe names no script API, and its closure must hold none of the
  optional crates, `acacia-script-rs` among them; the surface probe turns on `std` and `script` beside every package
  feature. The plugin API probe turns on `editor-assets` and `editor` without `script`, names an item of every
  `editor` submodule and the plugin ABI, imports only `acacia`, and checks `script` stays off. The editor macro probe
  turns on `editor` and `script` and expands every editor attribute that registers a window, panel, inspector, tool,
  preview or processor through the facade alone. The testing probe turns on `test-harness` alone, runs a script on
  `ScriptHarness`, registers an `#[acacia_test]` case and derives a `ZoneOverride`. The input probe runs `#[controls]`
  on the asset in the probe folder named after it, which `execute_probe` copies beside `main.rs`.
- Steps: `breadth.acacia` runs with `acacia-audio`, `acacia-physics2d`, `acacia-physics3d` and `acacia-tweening`;
  `fast.rust-facade` runs `rust_facade::` with `--no-default-features` and `--ignored`;
  `isolation.engine-no-std-aarch64-check` checks it with `--no-default-features` for `aarch64-unknown-none`.

## Entry points

- The module tree of `src/lib.rs`; a game reaches the engine through it, for example `acacia::script::ScriptCtx` and
  `acacia::physics3d::Rigidbody3D`, and an importer or editor plugin through `acacia::editor::assets::Importer` or
  `acacia::editor::windows::EditorWindow`.
