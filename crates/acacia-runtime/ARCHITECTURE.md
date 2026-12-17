# acacia-runtime

The game player: boots packed projects with their package plugins, scripts
and native plugins, for windowed, headless, server, Android and web runs.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Validates packed project data (`runtime.bin`, `catalog.bin`), runs
  boot, and adds compiled-in package plugins only when listed (`has_package`).
- Hosts C# scripts (CoreCLR or NativeAOT), Rust scripts (`NativeScriptHost`),
  and native plugins (dylib or embedded); shares assembly via `PlayerComposition`.
- Must not enable a tooling feature on any reachable dependency edge
  (`edge-feature-purity` lists it in `GAME_LINKABLE_ROOTS`).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs`, `src/main.rs` | Run functions, error types, C exports, `android_main`; the binary picks server, windowed or headless by feature |
| `src/boot.rs`, `src/boot/native.rs`, `src/project_boot.rs` | `AppBoot`, `build_app`, `build_test_app`; project loading and the boot sequence |
| `src/config.rs`, `src/asset_data.rs`, `src/env_overrides.rs`, `src/project_time.rs` | `RuntimeConfig` from the manifest; data discovery and mounting; `EnvOverrides`; fixed timestep and controlled clock |
| `src/plugins/` | Plugin assembly: `pipeline` (2D-only or standard path), `base` (core, domain, media, render support), `render`, `packages`, `tail` (UI, graph view, window output) |
| `src/player_composition.rs`, `src/graphics.rs`, `src/graphics_backend_override.rs`, `src/offscreen_screen.rs` | `PlayerComposition`, `PlayerGraphics`, `PlayerOutput`; backend selection; the `ACACIA_GRAPHICS_BACKEND` override, built in every feature set; the screen a host presents offscreen frames on |
| `src/world_boot.rs`, `src/scene_assets.rs`, `src/server_loop.rs` | Startup node, server node load policy, baked renderer merge; script asset references of scenes, data assets left out; the server's fixed-tick loop |
| `src/managed_scripts/`, `src/coreclr_host.rs`, `src/ffi_exports.rs`, `src/package_ffi.rs` | C# hosting, native plugin loading, play sessions and reload; the shared CoreCLR host; keeping P/Invoke exports linked; generated `-ffi` package registration |
| `src/pending_scripts/`, `src/pending_script_diagnostics.rs`, `src/rust_scripts.rs` | Attaching authored scripts, the per-frame attach pass, native Rust scripts |
| `src/web.rs`, `src/web/`, `src/web_boot.rs`, `src/web_settings.rs`, `src/android.rs` | Web entry, boot data fetch, managed bridge; the browser-free web boot steps (app ownership hand-off, scripting-off metadata check, canvas id check) that the host test build also compiles; Android asset extraction |
| `src/application.rs`, `src/persistence.rs`, `src/inspect_remote.rs`, `src/logging.rs` | `APPLICATION_PLUGINS`; `PlayerPersistence`, the store's shutdown flush and its failed-write log each `LateUpdate`; `RemoteInspectionPlugin`, serving the providers plugins registered before it; `init_logging` |
| `build.rs` | Shader library path, symbol exports per platform, the Android C++ link group |

## Key types

- `AppBoot`: boot inputs (`at` data dir, `overrides`, `graphics` device,
  `prepare` hook after packages, assets and startup world, before scripts).
- `RuntimeConfig`: the decoded runtime manifest (packages, plugins,
  renderers, graphics, output, persistence).
- `StartupError` collects boot errors; `AppPreparationError`,
  `HeadlessRunError`, `NativeRunError`, `ServerRunError`, `ServerLoopError`,
  `GraphicsBackendOverrideError`, `FixedTimestepConfigError`,
  `PlayerCompositionError`, `NativeScriptHostError`,
  `ManagedInputHandlersError`, `ManagedTestDispatchError`,
  `ManagedPlayError`, `ManagedPlayOwnerError`, `ManagedPlayShutdownError`,
  `ManagedScriptDetachError`, `ManagedPlayReloadError` cover runtime,
  composition and scripting host failures.
- `PlayerComposition`: the plugins a packed player of the same project
  adds, in the same order, plus its renderer merge, for an unpacked one.
- `PlayerGraphics`: `Open` from settings, or a host-opened `Device`.
  `PlayerOutput`: `Window` or `Offscreen`.

## Flow

`build_app` adds `DefaultPlugins` (or `ServerPlugins`), `load_project` loads
`RuntimeConfig`, and `add_platform_plugins_for_config` adds the plugins before the
GPU, the device (on Linux `install_video_backends` puts `acacia-video-vulkan`
on it ahead of rav1d, once per process), then render, package and tail
plugins. `boot_project` runs: plugin product check, persistence, asset mount,
settings, fixed timestep, color space, audio output, application services, native
plugins, C# scripts, Rust scripts, data pre-cache, renderer merge, startup node,
`prepare`, script routing and the attach pass. `prepare_app_for_execution` then
shuts down an app that recorded a `StartupError` and returns the error.

## Invariants and decisions

1. Boot stops at the first failed step: each step records into
   `StartupError` and returns, and no run function starts such an app.
2. The data directory is absolute; `AppBoot::at` never falls back.
3. Only entry points read the environment (`EnvOverrides::read` in
   `process_overrides` and in `src/main.rs`); the library takes values.
4. Native plugins load before C# scripts: managed startup code can call a
   plugin, and a plugin can refuse to run before any game code starts.
5. An unplaceable script warns and stays pending; only integrity failures are
   fatal. `route_pending_scripts` routes Rust then C# (`Unroutable` only when all
   fail as missing); attach reruns at `PostRender` or `end_unrendered_frame`.
6. C# hosting uses CoreCLR when a `*.runtimeconfig.json` is staged in the
   `scripts` directory beside the data directory, else NativeAOT; staged
   files neither can load fail boot.
7. CoreCLR starts once per process, and one play session at a time owns
   it through a `CoreClrPlayLease` checked against its thread. Assembly
   load, reload and shutdown bind the live world through `world_ptr`,
   including shutdown's unregistering of gameplay zone schemas.
8. `validate_native_plugin_product`: a dylib product refuses embedded
   plugin metadata and the reverse, and an embedded product needs one.
9. A server loads nodes without `PRESENTATION_COMPONENTS`, and its loop
   runs fixed ticks with a catch-up limit, counting dropped ticks.
10. Renderers are baked at build time: `apply_project_renderer_merge`
    merges them via the render constructor registry before the startup
    node; malformed payloads fail boot.
11. `build.rs` exports `acacia_*` on Linux so managed `DllImport` finds it
    in the program, and keeps all sections on Windows GNU for `linkme`.
12. Persistence installs before scripts, and hooks run in reverse, so its
    shutdown flush waits up to 10 s for every save the scripts started.
13. Managed play's administrative reset, on every exit and reload path,
    first removes every managed UI listener slot (under `acacia-ui`), then
    runs the package resets, and only then does C#'s play exit free the
    GC handles it holds: no slot outlives the handle it owns.
14. A scene never waits on a data asset: its one owner is the data store,
    which the data pre-cache fills at boot, and no loader serves it. The
    script reference collector in `scene_assets` leaves out every reference
    whose catalog type is a registered data type, managed in the
    `DataAssetStore` or native by its header; missing and other references
    stay for readiness to load or report.

## Dependencies

- The core tier (`acacia-app`, `acacia-ecs`, `acacia-ffi-abi`,
  `acacia-node`, `acacia-loader`, ...); per package feature, the crates
  whose plugins and `-ffi` exports it adds (and `acacia-video-vulkan` on Linux);
  `acacia-script-cs`, `acacia-script-host`, `acacia-dylib`; `acacia-window`
  and `acacia-winit` under `internal-window`.
- Dependents: `acacia-runtime-cdylib`, `acacia-play-child`, `acacia-test-host`,
  `acacia-editor-runtime`, `acacia-editor-host`, `acacia-editor-app` and
  `acacia-launcher-app`; editor crates, most in tests.

## Features

- Package features and `scripting` are generated from the catalog
  (`CargoFeatureContext::Runtime`). `default` is hand-managed: the full
  player for cargo consumers; `acacia-build` passes
  `--no-default-features` and the project's selection.
- `server`: `ServerPlugins`, `run_server`, ctrlc. `internal-window`:
  `run_native`, `android_main`, the web entry.
- `scripting` (C#), `scripting-rs` (Rust, with UI listeners under `acacia-ui`);
  `native-plugin-dylib` (with `hot-reload`) or `native-plugin-embedded`.
- `application`: `APPLICATION_PLUGINS`, `acacia-console`. `profiler`:
  `ProfilerInspectionPlugin`. `remote-inspection`: `RemoteInspectionPlugin`.
  `project-tests`: `build_test_app`, `TestAppOptions`. `editor-host`:
  dependencies' authoring features. `test-fixtures`, `test-support`: off.
- Knobs `acacia-build` selects: `content-lz4` or `content-zstd`, `gamepad`,
  `input-maps` (native and managed), `parallel`, `physics3d-parallel`,
  `audio-web-worklet`, `wgpu-alternative`, `env-filter`, `tracing-max-*`.
  `internal-server-*` gives a server the data side of presentation packages.

## Testing

- Lib tests under `src/tests/` cover Rust script UI listeners on mounted
  canvases;
  `source_layout.rs` pins web boot order, `web_boot/` tests the
  browser-free web boot steps on the host, and `build_script.rs` runs
  `build.rs` per target to check its link directives. Nothing runs tests on
  wasm32. `breadth.acacia-runtime` needs dotnet.
- Named tests: `gpu.runtime-camera2d-jobs`, `net.headless-runtime`,
  `net.native-host-assets`, `fast.runtime-pending-script-diagnostics`,
  `fast.runtime-persistence-tests` (`tests/integration/persistence_interop/`),
  `fast.runtime-plugin-dylib-scripts`.
- Builds and lints: `fast.{,editor-}runtime-plugin-embedded-host`,
  `net.headless-native-sdk`, `isolation.runtime-{featureless,render3d}-build`,
  `isolation.runtime-wasm-{featureless,window,<package>}-check`,
  `isolation.runtime-wasm-{web,scaffold}-build`,
  `isolation.runtime-server-product-check`, `isolation.runtime-*-lint`.

## Entry points

- The `acacia-runtime` binary (an empty stub on wasm32); `run_native`,
  `run_headless_once`, `run_server`, `build_app`, `build_test_app`.
- C exports `acacia_runtime_entry` (headless), `acacia_runtime_run_native`
  (not Android), `android_main`; on the web `acacia_runtime_run_web`,
  `acacia_web_bridge_alloc`, `acacia_web_bridge_free`.
- `PlayerComposition`, `install_pending_script_attach_pass` and
  `shared_coreclr_host` for editor and test hosts.
