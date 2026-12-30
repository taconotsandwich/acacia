# acacia-script-cs

The C# scripting host: starts .NET through hostfxr (CoreCLR) or binds a
NativeAOT build, resolves the managed entry points of `Acacia.Engine`, and
gathers the core scripting C ABI into the crate the runtime links.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Hosts the managed runtime: finds hostfxr, starts CoreCLR or binds a
  NativeAOT library, checks the managed ABI handshake and resolves typed
  managed function pointers.
- Resolves the managed bridges: script and data dispatch, play mode,
  reload, project and assembly lifecycle, input handlers and FFI metrics.
- Re-exports `acacia-scripting-core` and `acacia-scripting-ffi`, merging
  their exports into one `ffi` module.
- Publishes managed FFI call counters on `acacia.scripting.ffi`. Owns no
  dispatch or scheduling; `acacia-scripting-ffi` does.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | Re-exports, the merged `ffi` module and the `ScriptingPlugin` wrapper |
| `src/hosting/hostfxr.rs`, `src/hosting/runtime.rs` | hostfxr discovery and loading; `CoreClrRuntime`, `ScriptingError`, self-contained detection |
| `src/hosting/bridge.rs`, `src/hosting/bridge/` | `CoreClrHost` and one resolver per managed bridge (`InputHandlerInspectionError`); `managed_types` names the managed types |
| `src/hosting/nativeaot.rs`, `src/hosting/nativeaot/` | `NativeAotRuntime`, loaded with `dlopen` or bound to the static archive on iOS |
| `src/hosting/abi.rs` | The managed ABI handshake and `ManagedHostKind` |
| `src/hosting/reload.rs` | `ReloadCallbacks`, `ManagedReloadError`, `full_reload` and `patch_reload` |
| `src/hosting/managed_fn.rs` | The sealed `ManagedFn` trait and `resolve` |
| `src/hosting/signal_stack.rs` | The Linux start-up function that leaves signal stacks to .NET |
| `ffi_inspection` | `FfiMetricsInspectionProvider`, `FfiMetricsError`, and its query, command and snapshot types |
| `test_harness` | Feature-gated (`test-harness`) `CoreClrTestHost`, core FFI export retention, and fixture-world script helpers for package tests |

## Key types

- `CoreClrHost`: a `Hostfxr` and `CoreClrRuntime` pair with its
  `ManagedHostKind`; it keeps resolved managed function pointers valid.
- `NativeAotRuntime`: the init, version, packet dispatch, data and play
  entry points of a NativeAOT build, plus its plugin library hooks.
- `ManagedHostKind`: `Editor` or `Player`; decides the capability bits the
  host asks of the managed build.
- `ReloadCallbacks`: the `ReloadBridge` calls behind a full reload
  (prepare, cancel, serialize, complete, deserialize) and a method-body patch.
- `ScriptingError`: every hosting failure.

## Flow

CoreCLR: `discover_hostfxr` finds hostfxr, `CoreClrRuntime` starts the
runtime, self-contained or framework-dependent as the
`runtimeconfig.json` says, and `resolve_dispatchers` resolves
`NativeEntry`, `ScriptBridge` and `DataBridge` into a `ScriptDispatcher`
and a `DataDispatcher`; `init_managed_runtime` does both steps. NativeAOT:
`initialize` checks the handshake, passes the staged field map path to the
managed init and returns the same two dispatchers. `acacia-runtime`
registers its enabled package FFI crates and adds `ScriptingPlugin`,
which registers the FFI metrics inspection provider and builds
the `acacia-scripting-ffi` plugin, then calls
`reconcile_managed_lifecycle_graph` after each load or reload. A full
reload loads the rebuilt assembly without running it, snapshots script
state, switches to the rebuilt code, re-resolves the bridge pointers with
`re_resolve_callbacks`, and restores the state.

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
   - The editor's Play loads the game and its libraries from bytes, since
     CoreCLR shares one image between the loads of a path; their
     `Assembly.Location` is empty. A player never reloads and loads by path.
   - `prepare_for_reload` refuses a build that cannot be loaded, or whose
     symbols are another build's, while the old code still runs.
6. On iOS, NativeAOT binds the statically linked archive, since `dlopen`
   of an app-private library is unavailable there.
7. On Linux, `build.rs` exports `acacia_*` from test binaries for `DllImport`.
   NativeAOT test hosts keep their managed imports through
   `bindings/output/ffi_retain.rs`, with `acacia-core` for core exports. It
   names the spline exports too, so the hosts link `acacia-spline-ffi`.
8. On Linux, `signal_stack` handles SIGSEGV and SIGBUS from before `main`,
   which keeps Rust from giving threads a signal stack too small for .NET's
   fault handler: a null dereference in C# is an exception, not a crash.
   Rust's stack overflow message is lost with it.

## Dependencies

- `acacia-ffi-abi`, `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-script-fields`, `acacia-script-time`, `acacia-app`, `acacia-ecs`,
  `acacia-inspection`; `acacia-dylib`, `libloading` and, on Linux, `libc`
  under `dotnet`; `acacia-core` and `xxhash-rust` under `test-harness`;
  the tests link `acacia-spline-ffi`.
- Dependents: `acacia-runtime`, `acacia-editor-host`,
  `acacia-editor-runtime`, `acacia-import`, and package `-ffi` crates
  (as a dev-dependency with `test-harness`).

## Features

- `dotnet`: turns on every `hosting` module (not on wasm32).
- `test-harness`: enables `dotnet`, `acacia-script-fields/managed`,
  `acacia-core`, `xxhash-rust`, and `pub mod test_harness` for package
  `-ffi` CoreCLR runtime tests.
- `authoring` and `profiler` forward to `acacia-scripting-ffi`. Dimension
  features forward to `acacia-scripting-ffi`.
- `test-fixtures`: forwards to `acacia-scripting-ffi`, which then builds the
  script harness and its exports; `acacia-runtime`'s `test-fixtures` turns it on.

## Testing

- `tests/dotnet_hosting.rs` builds `tests/fixtures/TestAssembly` with the
  pinned SDK and hosts it.
- `tests/script_lifecycle.rs` (requires `test-harness`) runs core C# scripts from
  `tests/fixtures/ScriptTestAssembly` and
  `tests/fixtures/ScriptPackageAssembly`. Package-specific CoreCLR tests
  live in each owning package crate and link `test_harness`.
- `tests/managed_exports.rs` exercises the test host's own C ABI exports in
  isolation from the engine export list.
- `tests/integration/main.rs`: pure Rust `ffi_safety` with a layout
  snapshot, `nativeaot_hosting`, `parity`; `src/tests/` covers hosting,
  test harness, and inspection units.
- Steps: `breadth.acacia-script-cs` and its `nativeaot` and
  `nativeaot-parity` rows; `coreclr.hot-reload-state`,
  `coreclr.managed-abi-handshake`, `net.clr-node-spawn`,
  `net.clr-node-reparent`, `net.clr-node-clone`, `net.managed-reparent-2d`.
  Many run one test by exact name, so renaming the test breaks the step.

## Entry points

- `ScriptingPlugin`, added by `acacia-runtime` and
  `acacia-editor-runtime`; it registers `FfiMetricsInspectionProvider`.
- `CoreClrHost`, for `acacia-runtime`, `acacia-editor-host` and
  `acacia-import`; `NativeAotRuntime` and the reload functions, for
  `acacia-runtime`.
- `acacia_ffi_main_program_marker`, kept linked by `acacia-runtime`.
