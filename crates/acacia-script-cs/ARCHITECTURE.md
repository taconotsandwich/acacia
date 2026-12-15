# acacia-script-cs

The C# scripting host: starts .NET through hostfxr (CoreCLR) or binds a
NativeAOT build, resolves the managed entry points of `Acacia.Engine`, and
gathers the core and package scripting C ABI into the one crate the
runtime links.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Hosts the managed runtime: finds hostfxr, starts CoreCLR or binds a
  NativeAOT library, checks the managed ABI handshake and resolves typed
  managed function pointers.
- Resolves the managed bridges: script and data dispatch, play mode,
  reload, project and assembly lifecycle, input handlers and FFI metrics.
- Re-exports `acacia-scripting-core` and `acacia-scripting-ffi`, merging
  their exports into one `ffi` module.
- Links the package FFI crates its package features select, and
  registers them before the scripting plugin builds.
- Publishes managed FFI call counters on `acacia.scripting.ffi`. Owns no
  dispatch or scheduling; `acacia-scripting-ffi` does.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | Re-exports, the merged `ffi` module and the `ScriptingPlugin` wrapper |
| `package_ffi` | Generated `register`, which calls each linked package FFI crate's `register` |
| `src/hosting/hostfxr.rs`, `src/hosting/runtime.rs` | hostfxr discovery and loading; `CoreClrRuntime`, `ScriptingError`, self-contained detection |
| `src/hosting/bridge.rs`, `src/hosting/bridge/` | `CoreClrHost` and one resolver per managed bridge (`InputHandlerInspectionError`); `managed_types` names the managed types |
| `src/hosting/nativeaot.rs`, `src/hosting/nativeaot/` | `NativeAotRuntime`, loaded with `dlopen` or bound to the static archive on iOS |
| `src/hosting/abi.rs` | The managed ABI handshake and `ManagedHostKind` |
| `src/hosting/reload.rs` | `ReloadCallbacks`, `ManagedReloadError`, `full_reload` and `patch_reload` |
| `src/hosting/managed_fn.rs` | The sealed `ManagedFn` trait and `resolve` |
| `ffi_inspection` | `FfiMetricsInspectionProvider`, `FfiMetricsError`, and its query, command and snapshot types |

## Key types

- `CoreClrHost`: a `Hostfxr` and `CoreClrRuntime` pair with its
  `ManagedHostKind`; it keeps resolved managed function pointers valid.
- `NativeAotRuntime`: the init, version, packet dispatch, data and play
  entry points of a NativeAOT build, plus its plugin library hooks.
- `ManagedHostKind`: `Editor` or `Player`; decides the capability bits the
  host asks of the managed build.
- `ReloadCallbacks`: the `ReloadBridge` calls behind a full reload
  (prepare, serialize, complete, deserialize) and a method-body patch.
- `ScriptingError`: every hosting failure.

## Flow

CoreCLR: `discover_hostfxr` finds hostfxr, `CoreClrRuntime` starts the
runtime, self-contained or framework-dependent as the
`runtimeconfig.json` says, and `resolve_dispatchers` resolves
`NativeEntry`, `ScriptBridge` and `DataBridge` into a `ScriptDispatcher`
and a `DataDispatcher`; `init_managed_runtime` does both steps. NativeAOT:
`initialize` checks the handshake, passes the staged field map path to the
managed init and returns the same two dispatchers. `acacia-runtime` then
adds `ScriptingPlugin`, which runs `package_ffi` registration and builds
the `acacia-scripting-ffi` plugin, and calls
`reconcile_managed_lifecycle_graph` after each load or reload. A full
reload snapshots script state, swaps the assembly, re-resolves the bridge
pointers with `re_resolve_callbacks`, and restores the state.

## Invariants and decisions

1. `discover_hostfxr` never falls back to a machine-wide .NET: a hostfxr
   bundled beside the app wins, since a self-contained game must host its
   own runtime; otherwise the path recorded in the
   `DOTNET_HOSTFXR_MARKER_FILE` marker. Tooling with only a .NET root
   uses `discover_hostfxr_in`.
2. The handshake carries the version (`MANAGED_ABI_VERSION`) in the low 16
   bits and capabilities above. `validate_managed_abi` requires an exact
   capability match both ways: an editor build (`-p:AcaciaEditor=true`)
   never loads in a player, a player build never in the editor, and the
   error names the rebuild that fixes it.
3. Managed types are resolved by name from `managed_types`;
   `string_resolved_managed_types_resolve_through_the_production_host`
   checks every name against a real build.
4. `resolve` is the one place a host pointer becomes a function pointer,
   and `ManagedFn` is sealed to the signatures the engine resolves.
5. `enable_modifiable_assemblies` runs first in `main`, before any thread
   starts: CoreCLR reads `DOTNET_MODIFIABLE_ASSEMBLIES` only from the
   process environment. Without it an edit reloads the whole assembly
   instead of applying a metadata update.
6. On iOS, NativeAOT binds the statically linked archive, since `dlopen`
   of an app-private library is unavailable there.
7. `src/package_ffi.rs` and the package features are generated from
   `crates/acacia-engine-packages/catalog/packages.toml` by
   `just packages sync --write`.
8. On Linux, `build.rs` exports `acacia_*` from test binaries for `DllImport`.
   NativeAOT test hosts keep their managed imports through
   `bindings/output/ffi_retain.rs`, with `acacia-core` for core exports.

## Dependencies

- `acacia-ffi-abi`, `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-script-fields`, `acacia-script-time`, `acacia-app`, `acacia-ecs`,
  `acacia-inspection`; `acacia-dylib` and `libloading` under `dotnet`;
  optional package FFI crates and `acacia-net`.
- `edge-feature-purity` follows the optional edges the package features
  switch on: none may turn on an authoring or editor feature below.
- Dependents: `acacia-runtime`, `acacia-editor-host`,
  `acacia-editor-runtime` and `acacia-import`.

## Features

- `dotnet`: turns on every `hosting` module (not on wasm32).
- Package features (`acacia-*`, `scripting`, `scripting-rs`), generated
  as above: each links its package FFI crates into `package_ffi`. Among
  them, `acacia-networking` also turns on `acacia-net` `script-bridge`.
- `authoring` and `profiler` forward to `acacia-scripting-ffi`. Dimension
  features forward to the FFI crates, and `input-maps` to `acacia-input-ffi`.
- `internal-terrain-authoring`: the terrain authoring exports, reached
  through `acacia-runtime` from the editor.
- `audio-wav`, `audio-convolution`, `audio-analysis`: forward to
  `acacia-audio-ffi`.
- `test-fixtures`: exports the managed engine test suite calls;
  `test-support`: what this crate's own tests and benches need.

## Testing

- `tests/dotnet_hosting.rs` builds `tests/fixtures/TestAssembly` with the
  pinned SDK and hosts it.
- `tests/script_lifecycle.rs` runs C# scripts from
  `tests/fixtures/ScriptTestAssembly` and
  `tests/fixtures/ScriptPackageAssembly`; its package modules, such as
  `network` and `terrain`, need their package feature and `test-support`.
  The UI probe registers and removes a live listener.
- `tests/integration/main.rs`: pure Rust `ffi_safety` with a layout snapshot, `nativeaot_hosting`, `parity`; `src/tests/` covers hosting
  and inspection units; the `audio_processors` bench needs `acacia-audio`.
- Steps: `breadth.acacia-script-cs` and its `audio-processors`,
  `nativeaot`, `nativeaot-parity`, `terrain`, `ui-presentation` rows;
  `coreclr.hot-reload-state`, `coreclr.managed-abi-handshake`, the
  `behavior.scheduling.script-lifecycle` and three
  `behavior.native-managed.*` steps, `net.clr-node-spawn`,
  `net.clr-node-reparent`, `net.clr-node-clone`,
  `net.clr-asset-replication`, `net.managed-reparent-2d`,
  `formal.reachability.benchmark-workloads`. Many run one test by exact
  name, so renaming the test breaks the step.

## Entry points

- `ScriptingPlugin`, added by `acacia-runtime` and
  `acacia-editor-runtime`; it registers `FfiMetricsInspectionProvider`.
- `CoreClrHost`, for `acacia-runtime`, `acacia-editor-host` and
  `acacia-import`; `NativeAotRuntime` and the reload functions, for
  `acacia-runtime`.
- `package_ffi` `register` and `acacia_ffi_main_program_marker`, kept
  linked by `acacia-runtime`.
