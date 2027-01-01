# acacia

The one engine crate a game's Rust scripts and native plugins name, audio processor plugins aside, which name the
dependency-free `acacia-audio-plugin-api`: its modules are made of engine crates' `script` modules, one module per
`Acacia.Engine` namespace past the core tier, with every optional subsystem behind a feature named by its engine
package id.

Package: none. Zone: runtime.

## Responsibilities

- Re-exports engine crates' `script` modules: the core tier every game links, one crate's `script` per module, the
  optional tier its features select, one module per `Acacia.Engine` namespace, and `acacia-script-rs`'s `script` with
  the `script` feature; a game names one dependency, not one per crate, and reaches only the script API.
- Links the script API only for a crate that turns on `script`: a plugin that names `acacia` without it, such as one
  that only exports C functions through `plugin`, loads as a library in Play and player builds.
- The editor is extended in C# alone, so the facade carries no editor API.
- Uses the engine package ids as feature names, the same ids a C# game lists in `<name>.acaprj`.
- Builds as `no_std` with `alloc` when `std` is off.
- Carries the hidden `__private` module the engine's macros expand through in a game: `script` (`script`), `input`
  (`acacia-input`), `net` (`acacia-networking`), `testing` (`test-harness`) and `zone` (`std`).
- Holds no code of its own: no engine logic and no `unsafe` code (`forbid(unsafe_code)`).
- Must not turn on a tooling feature on any dependency edge it reaches (`edge-feature-purity`).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The core tier modules, `script`, `testing`, `__private` and one module per namespace: `pub use <crate>::script as <module>` for a crate that holds the namespace alone, or a `pub mod` that lists items of several script modules by name |
| `tests/integration/` | The integration binary: `tween_targets` and the `rust_facade` probes |

## Key types

- `script`: the script API (`#[script]`, `ScriptCtx`, the callbacks, `AssetHandle`, ...) with `script`;
  `testing` (`acacia-test`'s `script`): `#[acacia_test]` and the SDK its cases use, and `ScriptHarness`, the world a
  game's `cargo test` drives its scripts in, with `test-harness`.
- Core tier modules: `app`, `core`, `curves`, `ecs`, `loader`, `node` and `plugin` (`acacia-dylib`'s
  `export_plugin!` and `PluginHost`). `core` also holds `acacia-tree`'s serialization hooks, which C# keeps in the
  root namespace with the rest of it. Curves
  (`Curve`, `Ease`, `FloatCurve`, ...) and splines (`Spline2D`, ...) are only in `curves`, as C# `Acacia.Engine.Curves`.
- `mathematics`: the `Acacia.Engine.Mathematics` items of `acacia-core`'s script module, `Uuid`, and the `glam`
  types with a C# counterpart or in a script signature, and `EulerRot` for `Quat`'s Euler conversions. `zones`:
  `acacia-zone`'s script module, on with `std`, which the crate needs; C# gates Zones on the core.
- Optional modules take the names of their C# namespaces, not of their crates: `networking` is `acacia-net`,
  `tweening` `acacia-tween`, `lighting2d` and `lighting3d` `acacia-light2d` and `acacia-light3d`, `environments`
  `acacia-environment`, `particles` `acacia-vfx` (on either particle feature).
  `tilemap` (`acacia-tilemap-core`), `tilemap2d` (`acacia-tilemap`) and `tilemap3d` (`acacia-tilemap3d`) each turn
  on with their package (`tilemap` on either); `terrain2d` and `terrain3d` are `acacia-terrain2d` and `acacia-terrain`.
- Modules listing items by name per C# namespace: `animation3d` (`acacia-animation3d` without its `BlendShapes` and `BlendShapeError`, which C# has in `Rendering3D` and `rendering3d` lists), `animation` (`acacia-core`'s `Playback*` and `acacia-animation-core`'s shared graph, tag, checkpoint, bone, root-motion and ragdoll items; either animation package),
  `compute` (`acacia-compute`'s `ComputeShader`/`ComputeBuffer`/`AsyncGpuReadback`, `ComputeKernel`, `ComputeInput`, `GpuReadbackRequest`), `physics` (`BodyType`, `CombineMode`, `PhysicsEventPhase`, `CollisionFilter`,
  `CollisionSettings`; either physics package), `post` (its 3D overrides with `acacia-rendering3d`), `rendering`
  (camera, `CameraRenderOverrides`, `CullingParams`, `CullingResults`, `RenderPipelineEvents`/`RenderPipelineEvent`/`RenderPipelineEventKind`, sort, texture (`Texture`, `TextureRef`, `TextureKind`, `RenderTexture`, `acacia-rendering-script`'s `RuntimeTexture`/`RuntimeRenderTexture`/`RenderTextureDescriptor`/`ScreenCapture`/`ScreenCaptureRequest`), `Shader`, `ReadbackError`, `FilterMode`, `Font`, `GlyphRasterMode`, `TextRenderer`, `ColorSpace`, `RenderLayerMask`, `RenderLayerSettings`, `SortLayer`, `SortOrder`, `TextureWrapMode`, `RenderPassEvent`, `MaterialInstance`, `MaterialPassTag`,
  `AcaciaRenderPipeline`, `AcaciaRenderPipelineFrame`, script feature passes, `Graphics`, `GraphicsDeviceLimits`, `GraphicsScriptExt`, `ColorVision`, its enums and `ColorVisionError`), `rendering2d` (`acacia-render2d` and `acacia-rendering2d-script`'s `Camera2DScriptExt`/`Camera2DError`), `rendering3d` (`acacia-render3d`, `acacia-material`, `acacia-mesh`, `acacia-line`, the 3D
  settings of `acacia-render` and `acacia-post`, `SkinInfluence`, `SkinInfluences`, `SkinInfluencesError`, `MaterialId`, `ProjectionType`), `persistence` (save types,
  `Options`, `OptionsType`, `SaveSystem` with `script`) and `window` (`acacia-window` with `Monitors`, `FileDialogFilter`, `FileDialogOptions`, `WindowSafeArea`, `ScreenOrientation`, `ScreenOrientations`, `acacia-window-script`'s `Window`, `Cursor` and under `acacia-input` `CursorError`,
  `WindowMode`, `PresentMode`, `CursorLockMode`, `CursorMode`). `app`, `core`, `ecs` and `script` stay whole and keep what they share with these.
- Packages with no script items (`acacia-cameras`, `acacia-timeline`) have a feature but no module.

## Invariants and decisions

1. The package features and their `dep:` entries are generated by `just packages sync --write` from each package's
   `facade_features` and `facade_feature_entries` in `crates/acacia-engine-packages/catalog/packages.toml`. `default`,
   `std`, `script`, `test-harness`, `dimension-2d`, `dimension-3d` and the `audio-*`
   features are hand-managed, under `acacia-runtime`'s names where it has them; the 2D and 3D packages' entries name
   the dimension features.
2. The core tier names no codec on `acacia-loader`: `acacia-runtime`'s `content-lz4` and `content-zstd` pick the one
   decoder a build packs with, and a codec named here would add it to every facade game.
3. `acacia-input` comes with default features off but `action-maps`, which `input::controls` needs, so the gamepad
   provider is chosen where the game compiles; native-plugin scripts use the provider-agnostic input API.
4. Every linked crate has a module here. A crate the runtime switches features of,
   such as the window backend, is not named here: its defaults would turn on what a project turned off.
5. `tween_targets` compiles through the facade because tests of `acacia-tween` alone cannot see a missing feature
   forwarding edge.
6. A module re-exports `script` modules or their items and nothing else, `glam` and `uuid` aside: what
   a game needs from a crate goes into that crate's `script` module, so the twin check sees it. Past the core tier a
   module is one `Acacia.Engine` namespace, missing twins aside; one fed by several crates or by part of one lists its
   items by name, never by glob, and lists every item of a script module it draws from that no module re-exports
   whole (`rust.facade-script-items` in `acacia-dev-policy`).
7. `acacia-script-rs` is optional and only `script` turns it on; every other feature names it weakly, and a package's
   feature forwards each script feature its runtime feature turns on (`acacia-script-rs?/ui`). The native plugin build
   links a plugin statically when the plugin itself turns `script` on; without it a plugin loads as one naming
   `acacia-dylib` alone.
8. No feature reaches `acacia-editor-rs`: the Rust editor SDK is the engine's
   own, for the package editors linked into the editor.

## Dependencies

- Core tier: `acacia-app`, `acacia-core`, `acacia-curve`, `acacia-dylib`, `acacia-ecs`,
  `acacia-loader`, `acacia-node`, `acacia-spline`, `acacia-tree` (all with default features off), `glam`, `uuid`.
- Optional tier: one crate per `dep:` a package's facade entries turn on; `acacia-script-rs` (`plugin`) under
  `script`; `acacia-zone` under `std`.
- `edge-feature-purity` checks `acacia` as one of the two `GAME_LINKABLE_ROOTS`, with `acacia-runtime`.
- Dependents: none.

## Features

- `default`: the windowed 3D game, `std`, `acacia-input`, `acacia-window` and `acacia-rendering3d`.
- `std`: the core tier's standard-library features and `acacia-zone` for `zones`, and nothing else: a dimension on in
  a game's plugin and off in the host would give the two images different transform types.
- `script`: `acacia-script-rs` and the `script` module, the script API a crate needs to declare scripts, and the
  `native-scripts` of `acacia-spline` and of every optional crate with Rust script calls (the animation, audio,
  behavior, lighting, particles, physics and terrain crates) when its package is on. A plugin that turns it on links
  the script API: Play and player builds link it statically, and a player build needs the Rust Scripting package.
- `test-harness`: `std`, `script` and `acacia-test` with `native` for `testing`; a game turns it on in its
  `[dev-dependencies]` and its `acacia-tests` feature alone, so no player build carries it.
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
  feature. The testing probe turns on
  `test-harness` alone, runs a script on
  `ScriptHarness`, registers an `#[acacia_test]` case and derives a `ZoneOverride`. The input probe runs `#[controls]`
  on the asset in the probe folder named after it, which `execute_probe` copies beside `main.rs`. The `audio_mixer`
  probe compiles a `#[script]` accessing concrete `acacia::audio::{AudioMixer, AudioBanks}` and `AudioBusId` constants.
- Steps: `breadth.acacia` runs with `acacia-audio`, `acacia-physics2d`, `acacia-physics3d` and `acacia-tweening`;
  `fast.rust-facade` runs `rust_facade::` with `--no-default-features` and `--ignored`;
  `isolation.engine-no-std-aarch64-check` checks it with `--no-default-features` for `aarch64-unknown-none`.

## Entry points

- The module tree of `src/lib.rs`; a game reaches the engine through it, for example `acacia::script::ScriptCtx` and
  `acacia::physics3d::Rigidbody3D`.
