# acacia-runtime

The game player: boots packed projects with their package plugins, scripts
and native plugins, for windowed, headless, server, Android and web runs.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Validates packed project data (`runtime.bin`, `catalog.bin`), runs boot,
  and adds compiled-in package plugins only when listed (`has_package`).
- Hosts C# scripts (CoreCLR or NativeAOT), Rust scripts (`NativeScriptHost`)
  and native plugins (dylib or embedded); `PlayerComposition` shares assembly.
- Must not enable a tooling feature on any reachable dependency edge
  (`edge-feature-purity` lists it in `GAME_LINKABLE_ROOTS`).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs`, `src/main.rs`, `src/boot.rs`, `src/boot/native.rs`, `src/project_boot.rs`, `src/config.rs`, `src/asset_data.rs`, `src/launch.rs`, `src/project_time.rs`, `src/compute_bridge.rs`, `src/cursor_picture.rs`, `src/plugins/` | Run functions, error types, C exports, `android_main`; the binary runs a server or a client by feature; `AppBoot`, `build_app`, `build_test_app`; project loading and the boot sequence; `RuntimeConfig` from the manifest; data discovery and mounting; `launch_values`, the Android launch file, the launch values of a page address, `player_output`, the rule that reads `instance.view`, and the lines of published launch values; fixed timestep and controlled clock; `compute_bridge` (`RenderGraphComputeBridge` and `resolve_compute_texture_bindings_system` when `acacia-compute` + `acacia-rendering`, handing a pass's texture writes over by graph texture name and resolving bound texture assets in linear space before `ComputeDispatch`); `cursor_picture` (`resolve_script_cursor_picture`, resolving `CursorState`'s `TextureRef` into a `WindowCursorImage` in `EarlyUpdate` before `INPUT_POLL_SET` when `acacia-input` + `acacia-window` + `acacia-rendering`); Plugin assembly: `pipeline`, `base`, `render`, `packages`, `tail`; with `acacia-input` and `acacia-window`, `base` claims the window's text input for the scripts' text sessions each `LateUpdate` |
| `src/player_composition.rs`, `src/graphics.rs`, `src/graphics_backend_override.rs`, `src/offscreen_screen.rs`, `src/world_boot.rs`, `src/scene_assets.rs`, `src/headless_loop.rs` | `PlayerComposition`, `PlayerGraphics`, `PlayerOutput`; backend selection; the `ACACIA_GRAPHICS_BACKEND` override, built in every feature set; the screen a host presents offscreen frames on, which reports an empty monitor list; Startup node; script asset references of scenes, data assets left out; the fixed-tick loop of a server and of a headless client |
| `src/managed_scripts/`, `src/coreclr_host.rs`, `src/ffi_exports.rs`, `src/package_ffi.rs`, `src/test_world.rs` (`test-fixtures`: `acacia_test_world_*` and `acacia_script_harness_install`, which builds the C# script harness's world as a headless player's, every enabled package and the scripting host's plugins, and binds it through the scripting crate, and with `authoring` `acacia_script_harness_add_component`, the editor's Add Component on a harness node; the test world install builds a headless player's world without the scripting host, with every enabled package but `acacia-tweening` (the managed tween suites choose their capacity), with `acacia-rendering` `assemble_renderers` assembles its camera renderers at empty quality levels and `drain_dropped_handles` runs the texture/readback/compute/runtime-mesh release drains, with `acacia-compute` `acacia_test_compute_readback_*` pins an `App` over `acacia-gpu`'s in-memory `TestDevice` with `GpuPlugin` and `GpuComputePlugin`, and `load_zone_profile`/`load_float_curve` load documents into its asset server), `src/pending_scripts/`, `src/pending_script_diagnostics.rs`, `src/rust_scripts.rs` | C# hosting, native plugin loading, play sessions and reload; the shared CoreCLR host; keeping P/Invoke exports linked; generated `-ffi` package registration; Attaching authored scripts, the per-frame attach pass, native Rust scripts, whose shutdown hook ends their input session after detaching them |
| `src/web.rs`, `src/web/`, `src/web_boot.rs`, `src/web_settings.rs`, `src/android.rs`, `src/application.rs`, `src/persistence.rs`, `src/inspect_remote.rs`, `src/logging.rs` | Web entry, boot data fetch, managed bridge; the browser-free web boot steps (launch values, app ownership hand-off, scripting-off metadata check, canvas id check) that the host test build also compiles; Android asset extraction; `APPLICATION_PLUGINS`; `PlayerPersistence`, whose install also sets the store C# threads with no world bound reach (`acacia_persistence_ffi::set_store`), the shutdown hook that takes it back from them and then flushes the store, its flush when the application loses focus, on the web its drain of the queued writes, and its failed-write log each `LateUpdate`; `script_persistence_seam`, which hands Rust scripts the world's `SaveSystem`, `Options` and `PersistenceRegistry` as one `PersistenceStore` (a script's handle shares that store, so one kept past exit keeps the store and its worker alive); `RemoteInspectionPlugin`, serving the providers plugins registered before it, and in a browser the connection to the relay at `inspect.connect`; `init_logging` |

## Key types

- `AppBoot`: boot inputs (`at` data dir, `launch_values`, `graphics`,
  `prepare` hook after packages, assets and startup world, before scripts);
  `RuntimeConfig` is the decoded runtime manifest (`save_name` keys persistence).
- `StartupError` collects boot errors; run, loop, composition and scripting host failures have their own errors
  (`HeadlessRunError`, `NativeRunError`, `ServerRunError`, `NativeScriptHostError`, `ManagedPlayError`, ...).
- `PlayerComposition`: the plugins a packed player of the same project
  adds, in the same order, its window settings and its renderer assembly,
  for an unpacked one. `PlayerGraphics` is `Open` from settings or a host's
  `Device`; `PlayerOutput` is `Window`, `Offscreen` or `Headless`.

## Flow

`build_app`, or `boot_web_app` in a browser, puts the `LaunchValues` in the world before `DefaultPlugins` (or
`ServerPlugins`); `load_project` loads `RuntimeConfig`, puts its `[launch]` values under the process's own, as the web
boot does, and reads `world.startup` and a client's `player_output`; `add_platform_plugins_for_config` adds the plugins
before the GPU, the device, then render, package and tail plugins. `boot_project` runs: plugin product check, persistence, asset mount, engine settings (deferring unowned project files), window
(`apply_window_settings`), fixed timestep, color space, audio output, application services, native plugins, C#
scripts, Rust scripts, `finalize_runtime_project_settings`, data/settings pre-cache, renderer assembly, startup node, `prepare`, script routing and the attach
pass. Once per process the native `install_video_backends` puts Vulkan Video (Linux, Windows; needs the device)
or VideoToolbox (macOS; imports onto the device if any) ahead of rav1d; the web build installs none.

## Invariants and decisions

1. Boot stops at the first failed step: each step records into
   `StartupError` and returns, and `prepare_app_for_execution` shuts such an
   app down instead of running it.
2. The data directory is absolute; `AppBoot::at` never falls back. Only entry points read the environment and
   the arguments, for `launch_values`; the library takes the `LaunchValues`. `files/acacia_launch.txt`, which
   `acacia-run` writes, stands in for `--set` on Android, and the query of the page address in a browser. A link's
   author chooses that query, so `inspect.connect` is only a path on the page's own host, never another machine.
3. Native plugins load before C# scripts: managed startup code can call a
   plugin, and a plugin can refuse to run before any game code starts.
4. An unplaceable script, one whose type a reload took away among them, warns once and stays pending, at play start,
   in a reload and in a frame alike: the attach report counts it as `waiting`, and only integrity failures (`failed`)
   are fatal. `route_pending_scripts` routes Rust then C#; attach and native signals run at `PostRender` or `end_unrendered_frame`.
5. C# hosting uses CoreCLR when a `*.runtimeconfig.json` is staged in the `scripts` directory beside the data
   directory, else NativeAOT; staged files neither can load fail boot.
6. CoreCLR starts once per process, and one play session at a time owns it through a `CoreClrPlayLease`
   checked against its thread. Assembly load, reload and shutdown bind the live world through `world_ptr`,
   including shutdown's unregistering of gameplay zone schemas.
7. `validate_native_plugin_product`: a dylib product refuses embedded
   plugin metadata and the reverse, and an embedded product needs one.
8. A server loads nodes packed without its absent packages' components. A headless client keeps every plugin of its packages
   (installing CPU-side texture/compute registries and their `TextureRelease`/`ComputeRelease` drains without opening a GPU device, audio output or input device) and draws nothing. `headless_loop` runs both in fixed ticks with a catch-up
   limit, counting dropped ticks, until `AppExit`, Ctrl-C or SIGTERM; a tick first begins the window input frame, so the offscreen screen's answers reach the game.
9. Renderers are baked at build time: `PlayerComposition::apply_renderers`, the one seam native and web boot call,
   assembles them before the startup node; malformed payloads fail boot and a server assembles none. A host that
   bakes them first, as the editor does, compiles against `render_feature_registry`, what the plugins register.
10. `build.rs` (shader library path) exports
    `acacia_*` on Linux so managed `DllImport` finds it in the program, and
    keeps all sections on Windows GNU for `linkme`.
11. Persistence installs before scripts; hooks run in reverse, so the shutdown
    flush waits up to 10 s for every save. Losing focus runs it bounded to 2 s;
    the web drains queued writes each frame (4 ms) and on `pagehide`.
12. Managed play's administrative reset, on every exit and reload path, first removes every managed UI
    listener slot (under `acacia-ui`), then runs the package resets, and only then does C#'s play exit free
    the GC handles it holds: no slot outlives the handle it owns. A host starts managed play in boot order:
    `load_managed_play`, its world, then `attach_managed_play`. A reload refused in begin-exit drops the staged
    build and reopens managed and native services; a teardown refused before its first step keeps live scripts
    for retry. The session holds scripts a failed setup or reload saved; teardown restores them after ending live ones.
13. A scene never waits on a data asset: the data store the boot pre-cache fills is its one owner, and no
    loader serves it. The collector in `scene_assets` leaves out references to registered data types.
14. `build_app` and `boot_web_app` print published launch values as the last end-of-frame system and, for what is
    left, the last shutdown hook. A test host never does (`build_test_app`, `build_web_test_app`): standard output
    is the native test protocol, and the test reads the world.

## Dependencies

- The core tier (`acacia-app`, `acacia-ecs`, `acacia-ffi-abi`, `acacia-node`,
  `acacia-loader`, ...); per package feature, the crates whose plugins and
  `-ffi` exports it adds; `acacia-script-cs`, `acacia-script-host`,
  `acacia-dylib`; `acacia-window` and `acacia-winit` under `internal-window`;
  `acacia-video-vulkan` and `acacia-video-videotoolbox` under `acacia-video`; `acacia-curve` under `test-fixtures`.
- Dependents: `acacia-runtime-cdylib`, `acacia-play-child`,
  `acacia-test-host`, `acacia-editor-runtime`, `acacia-editor-host`,
  `acacia-editor-app`, `acacia-launcher-app`.

## Features

- Package features and `scripting` are generated from the catalog
  (`CargoFeatureContext::Runtime`). `default` is hand-managed: the full
  player for cargo consumers; `acacia-build` passes `--no-default-features`
  and the project's selection. `server`: `ServerPlugins`, `run_server`.
  `internal-window`: the window of `run_native`, `android_main`, the web entry.
  `scripting` (C#), `scripting-rs` (Rust, with UI listeners under
  `acacia-ui`); `native-plugin-dylib` (with `hot-reload`) or
  `native-plugin-embedded`. `application`: `APPLICATION_PLUGINS`,
  `acacia-console`. `profiler`: `ProfilerInspectionPlugin`.
  `remote-inspection`: `RemoteInspectionPlugin`. `project-tests`:
  `build_test_app`, `TestAppOptions`. `editor-host`: authoring features. Off:
  `test-fixtures` (harness exports; with `authoring`, its component export), `test-support`, `frame-timing` (forwards `acacia-winit?/frame-timing`; off in shipped builds).
- Knobs `acacia-build` selects: `content-lz4` or `content-zstd`, `gamepad`,
  `input-maps`, `parallel`, `physics3d-parallel`, `audio-web-worklet`,
  `wgpu-alternative`, `env-filter`, `tracing-max-*`; `internal-server-*`
  gives a server the data side of presentation packages.

## Testing

- Lib tests under `src/tests/` cover Rust script UI listeners on mounted canvases; `asset_types.rs` pins each package closure's loaders to the
  catalog's `asset_types`, both ways on a server; `server_tilemap3d.rs` checks a server's colliders and navmesh from a packed 3D tileset; `render_order.rs` (`test-support` and the render packages it names) pins
  the order each composition and default renderer draws in; `source_layout.rs` pins web boot order,
  `web_boot/` tests browser-free web boot steps, `build_script.rs` runs `build.rs` per target to check
  its link directives; `render2d.rs` checks the program image exports every retained managed import, and no `acacia_script_harness_*` symbol without `test-fixtures`, nor its component export without `authoring`. None runs on wasm32; `breadth.acacia-runtime` needs dotnet.
- Named tests: `breadth.acacia-runtime.behavior` (the tasks of enabled packages), `gpu.runtime-camera2d-jobs`, `net.headless-runtime`,
  `net.runtime-asset-types` (the `asset_types.rs` pin as a server), `net.runtime-server-tilemap3d-{physics,navigation}`, `net.native-host-assets`, `fast.runtime-pending-script-diagnostics`,
  `fast.runtime-persistence-tests` (`tests/integration/persistence_interop/`),
  `fast.runtime-plugin-dylib-scripts`, `gpu.render-integration` (`compute_bridge.rs`, from `acacia-render-integration`).
- Builds and lints: `fast.{,editor-}runtime-plugin-embedded-host`,
  `net.headless-native-sdk`, `isolation.runtime-{featureless,render3d}-build`,
  `isolation.runtime-wasm-{featureless,window,scripting,<package>}-check`,
  `isolation.runtime-wasm-{web,scaffold}-build`,
  `isolation.runtime-server-product-check`, `isolation.runtime-*-lint`.

## Entry points

- The `acacia-runtime` binary (an empty stub on wasm32); `run_native`,
  `run_headless_once`, `run_server`, `build_app`, `build_test_app`;
  `launch_values` and `player_output` for a host's own entry point.
- C exports `acacia_runtime_entry` (headless), `acacia_runtime_run_native`
  (not Android), `android_main`; on the web `acacia_runtime_run_web`,
  `acacia_web_bridge_alloc`, `acacia_web_bridge_free`.
- For editor and test hosts: `PlayerComposition`, `render_feature_registry`,
  `install_pending_script_attach_pass`, `shared_coreclr_host`.
