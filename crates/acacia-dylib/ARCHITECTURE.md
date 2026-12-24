# acacia-dylib

The native plugin ABI and both of its sides: how a plugin describes
itself, and how the engine opens, checks, runs, reloads and calls it.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Defines the plugin C ABI, mirrored in `include/acacia_plugin.h`.
- Gives Rust plugins `export_plugin!`, which builds the description and
  the entry symbol, and the plugin-side `set_last_error`,
  `guard_entry_point` and `profiler` client.
- Opens plugin libraries, checks their descriptions, runs `load` and
  `unload`, and keeps the export table engine Rust code calls through.
- Loads plugins linked into the executable, hot-reloads libraries, and
  checks native importer, editor plugin and prebuilt libraries.
- Builds as `no_std` with `std` off, for plugins on bare-metal targets.

## Layout

| Module | Responsibility |
|---|---|
| `abi` | The C ABI: `PluginInfo`, `PluginExport`, `PluginHost`, `LibMeta`, `NativePluginEntry`, the services (`LOG_SERVICE`, `PROFILER_SERVICE`, `EDITOR_SERVICE`) |
| `entry_point`, `last_error`, `profiler` | Plugin side: the panic guard and `load`/`unload` wrappers; the last-error slot C# reads; the profiler client over `ProfilerService` |
| `description`, `host` | Checking a description and running `load` (`PluginFault`); the static `HOST` table and `register_service` |
| `exports`, `linked` | The export table engine Rust code looks plugin functions up in; plugins linked into the executable (`LINKED_PLUGINS`, `LinkedPlugins`) |
| `dynamic`, `error`, `loader` | `DynamicLibrary` over libloading; `DylibError` and `format_error_chain`; opening a file and checking its plugin (`load_library`) |
| `registry` | `FunctionRegistry` and `LoadedLibrary`: load, digest-checked load, unload, leak and reload |
| `host_symbol` | `main_program_symbol_value`: a symbol of the main program, for an embedded host |
| `importer_dependencies`, `prebuilt_library` | Dependency checks for native importers and editor plugins; name and image checks for prebuilt libraries |
| `native_importer` | The native importer manifest and response ABI, `LoadedNativeImporter`; `NativeImporterExport`, the manifest of an `#[asset_importer]` plugin, with a fresh importer per request |
| `watcher` | `LibWatcher` and `WatchEvent`: library file changes for hot reload |
| `script` | The script API (`acacia::plugin`): `export_plugin!`, `PluginExport`, `PluginHost`, `PLUGIN_OK` and `set_last_error` for a game crate that exports C functions beside its scripts and, with `native-importer`, `#[asset_importer]`; the editor service table stays C-only (`acacia_plugin.h`), as Rust editor plugins use `acacia::editor` |

`src/lib.rs` holds `export_plugin!`, `dylib_filename`, `is_engine_import_name` and, with `native-importer`,
`__private` (`acacia::__private::plugin`): what `#[asset_importer]` expands to, the raw importer ABI and codec.

## Key types

- `PluginInfo`: a plugin's static description, returned by its entry
  symbol (`PLUGIN_ENTRY_PREFIX` plus the library name): ABI version,
  struct size, name, version, the `PluginExport` table (each with a
  signature such as `i32(f32)`) and optional `load` and `unload`.
- `PluginHost`: the table `load` receives; `get_service` finds a service
  table by name and version.
- `FunctionRegistry`: opened plugin libraries by name. Each
  `LoadedLibrary` stays resident while an `Arc` to it lives.
- `LinkedPlugins`: the linked plugins after `load`; dropping it unloads
  them, last loaded first.

## Flow

`FunctionRegistry::load` hands the path to `load_library`, which opens a
`DynamicLibrary`, resolves the entry named after the source file and
reads the description. `read_description` checks the ABI version first,
then the struct size, UTF-8 name and version, that the plugin exports or
hooks something (`EmptyPlugin`), and that no table or function is null.
The plugin's `load` runs with the `HOST` table; once it succeeds its
exports are published to the `exports` table, and unloading retires them.

For hot reload, `LibWatcher` reports a changed file after a quiet period;
`FunctionRegistry::reload` loads and checks a shadow copy, requires the
same plugin name (`ReloadNameMismatch`), runs the replacement's `load`,
and only then unloads the old image.

## Invariants and decisions

1. `PLUGIN_ABI` and `ACACIA_PLUGIN_ABI` match, as do the C and Rust
   layouts; the `c-plugin` fixture and the size snapshots hold this.
2. The ABI version is checked before anything else in a description is
   read, so a plugin built for another ABI fails cleanly.
3. The entry name comes from the source file, not the opened file: the
   registry may open a shadow or verified copy under a generated name.
4. No panic crosses the C boundary. The plugin's own copy of this crate
   catches it in `guard_entry_point`, `run_plugin_load` and
   `run_plugin_unload`; catching in the host is too late.
5. A plugin without `load` still gets `no_plugin_load`, which connects
   its last-error slot to the host's (`connect_host`), so its
   `set_last_error` reaches C# through `acacia_plugin_last_error`.
6. Each copy of the crate has its own export table and a plugin's copy is
   empty, so plugins cannot call each other through it. A lookup compares
   the caller's signature with the plugin's, so bindings from another API
   file fail the lookup, not the call. `plugin_function` looks up per
   call, since a reload retires addresses.
7. A reload runs the replacement's `load` before the old image's
   `unload`; on any failure the old library stays registered.
8. `leak_library` keeps a library's code resident for the process, since
   the script host holds raw pointers into a plugin's Rust script thunks.
9. The host copies a `NativeImporterResponse`, then releases it once.
10. Native importer and editor plugin images link only system libraries
    (editor plugins also public macOS frameworks), with no forwarded
    exports and no embedded search paths.
11. `tempfile` outside `native-importer` is a dev-dependency only, keeping
    it out of the `hot-reload` graph that ships in dev player builds.

## Dependencies

- `acacia-ffi-abi` for the shared export guard and checked table and string reads;
  `acacia-fs` (`watch`) for `hot-reload`; `acacia-asset` (`authoring`), `acacia-import-protocol` and
  `acacia-script-rs-derive` (`asset_importer`) for `native-importer`. Third-party:
  `libloading`, `linkme`, `object`, `spin`, `thiserror`.
- Dependents: `acacia-app`, `acacia-runtime`, `acacia-script-host`,
  `acacia-editor-rs`, `acacia-script-cs`, `acacia-import`,
  `acacia-project`, `acacia-editor-host`, `acacia-editor`,
  `acacia-editor-runtime`, `acacia-audio-event`, `acacia-audio-mixer`.

## Features

- `std` (default): the export table and linked plugins; off, the crate
  is `no_std`. `acacia-script-host` turns it on from its `std` feature.
- `host`: description checks, the host table and services;
  `native-plugin-embedded` in `acacia-app`.
- `library`: `DynamicLibrary`; `dotnet` in `acacia-script-cs`, `host` in
  `acacia-editor-rs`, `acacia-audio-event`, `acacia-audio-mixer`.
- `loader`: `FunctionRegistry` and the C# exports; `native-plugin-dylib`
  in `acacia-app` and `acacia-runtime`, `acacia-editor-host`.
- `host-symbol`: `main_program_symbol_value` and the C# exports for an
  embedded host; `native-plugin-embedded` in `acacia-runtime`.
- `importer-validation`: `importer_dependencies` and `prebuilt_library`;
  `acacia-project`.
- `hot-reload`: `FunctionRegistry::reload` and `watcher`; `hot-reload` in
  `acacia-app` and `acacia-runtime`.
- `native-importer`: `native_importer` and the digest-checked
  `load_verified`; `acacia-import`.

## Testing

- `src/tests/`: unit tests per module.
- `tests/integration/` (needs `loader`): `plugin_description`, `plugin_lifecycle`, `linked_plugins`,
  `native_importer_provenance` and the reload tests in `main.rs`; `support` builds each fixture with cargo and the C
  fixture against `include/`.
- `tests/fixtures/`: one plugin per case. The `script-*` fixtures are built by `acacia-editor-runtime` tests.
  `script-plugin` is a game's runtime plugin, so it names only the `acacia` facade; the image that publishes its
  script manifest is the `emit` package beside it. `test-plugin`, an importer plugin, and `linked-plugin-b` name the
  facade without `script`, so they load as libraries (`test-plugin` with `editor-assets`, and `NativeImporterExport`
  beside its own export table; the table acacia-bindgen generates for `linked-plugin-b` names `acacia::plugin`). acacia-bindgen's
  `generated_fixtures_match_their_api_files` checks the committed bindings of `c-plugin`, `linked-host` and
  `test-plugin`.
- Steps: `breadth.acacia-dylib`, `breadth.acacia-dylib.native-importer`, `breadth.acacia-dylib.hot-reload` (runs
  `test_reload` by name), `isolation.engine-no-std-aarch64-check`.

## Entry points

- For plugin authors: `export_plugin!` and `include/acacia_plugin.h`.
- For hosts: `FunctionRegistry`, `LinkedPlugins::load`, `LibWatcher`,
  `register_service`.
- C exports `acacia_plugin_last_error` and `acacia_plugin_check_export`, read by `dotnet/Acacia/Engine/PluginError.cs`
  and `dotnet/Acacia/Engine/CompilerServices/NativePluginSignatures.cs` and kept linked by `crates/acacia-runtime/src/ffi_exports.rs`.
