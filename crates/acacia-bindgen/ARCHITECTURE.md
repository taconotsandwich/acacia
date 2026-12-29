# acacia-bindgen

Generates the scripting bindings from the TOML API descriptors: Rust FFI
types and layout checks, the C# interop layer, the C header, the browser
bridge, timeline and UI contracts, and optional native plugin bindings.

Package: none. Zone: tooling.

## Responsibilities

- Reads the descriptors of every source in `API_SOURCE_DIRS` (the core
  catalog in `api/` and the `api/` directory of each domain FFI crate)
  and merges and checks them into one `ApiModel`.
- Emits every committed binding from that model; the `acacia-bindgen` binary
  writes them, or with `--check` names each committed file that drifted.
- Generates a native plugin's bindings from its own API file.
- Serves `acacia-build` the web bridge, and it and the audio editors
  the audio bus config.

## Layout

| Module | Responsibility |
|---|---|
| `api_sources` | `API_SOURCE_DIRS` and `compose`: every source's descriptor files, ordered by stem |
| `schema` | The descriptor format: `ApiFile`, `TypeDef`, `FunctionDesc`, `ParamDesc`, `FfiCallMode`, `FfiTargets`, `ManagedComponentDesc`, `MaterialSlot`, `MaterialProperties` |
| `loader` | `ApiModel` and `LoadError`: merging descriptors, checking type references, managed component enablement, material property names and texture slots, and Rust owners (`src/loader/rust_owner.rs`); C# namespaces |
| `validate`, `type_size` | Alignment-gap warnings; C sizes and alignments |
| `emit_rust`, `emit_material` | Rust FFI types with inline compile-time `size_of` and `offset_of!` layout assertions, managed component enablement and the retain list; the PBR parameter structs for Rust; the built-in material field table and the property keys with their hashes and layout rows |
| `emit_csharp` | C# FFI types (one `FfiTypes.g.cs` per declared namespace) and native methods, engine package conditions (`src/emit_csharp/packages.rs`), managed component kinds, descriptor keys |
| `emit_c_header` | `acacia.h` |
| `emit_web_bridge` | The browser bridge in `#![no_std]` Rust, Emscripten JS library and host JS (`emitters::emit_web_bridge_rust`, `emitters::emit_web_bridge_js`), with `lowering` (`undeclared_web_length`), `types`, `audio_processors`, `runtime`, `rust_parts` and the JS files under `src/emit_web_bridge/` |
| `emit_timeline`, `timeline_loader`, `timeline_validate` | Timeline track C# from `api/timeline/timeline.toml` |
| `emit_ui_properties` | UI property id declarations (`UIPropertyId.g.cs`) from `acacia-ui-style`; per-call `acacia_ui_*` P/Invokes and `FfiDomRect`/`FfiUIEvent` come from `api/ui.toml` |
| `emit_editor_routes` | Managed editor route constants (`RouteIds.g.cs`, each package route in its `#if`) and `EditorHostErrorKind.g.cs` |
| `emit_plugin` | `PluginBindings` from one plugin API file |
| `audio_bus_gen` | `load_audio_bus_config`, `next_available_project_bus_id`, `AudioBusEntry` |

## Key types

- `ApiModel`: the merged descriptors (types, functions, managed
  components, material slots and properties). `load_workspace` is the
  load every generated artifact comes from.
- `ApiFile`: one descriptor file: namespace, `ffi_group`, `package`,
  `targets`, its types, functions, managed components, slots and properties.
- `TypeDef`: one type. `rust_module` places its Rust definition in a
  package FFI crate; `rust_owner` names an external crate that includes
  the definition, which the engine reexports.
- `FfiCallMode`: how a function crosses the boundary, from `Direct` to
  `SnapshotRead`, `CommandWrite` or `AuthoringOnly`.
- `PluginBindings`: a plugin's C header, C#, Rust calls and Rust export
  table (naming `acacia::plugin`, so a plugin names only the facade), each with its file name.

## Flow

`ApiModel::load_workspace` resolves `API_SOURCE_DIRS` against the
workspace root, `compose` orders the descriptor files by stem, and the
loader merges them, failing on a duplicate stem or symbol (naming both
sources), an unknown type, inconsistent enablement or a bad Rust owner.
`validate` prints alignment warnings. The binary then emits:

- Rust into `bindings/output`: `ffi_types.rs`, `ffi_retain.rs`,
  `managed_component_enablement.rs`, `pbr_parameters.rs`,
  `builtin_material_fields.rs`, `material_property_keys.rs` and one file per
  Rust owner (`ffi_acacia_audio_plugin_api.rs`), plus `acacia.h`. Package
  module types go to `crates/acacia-<pkg>-ffi/src/ffi_types_<pkg>.rs`, split
  into part files above 640 lines; generated structs assert layout inline.
- C# into `dotnet/Acacia/Engine` (timeline in `Timeline/Generated`),
  `ComponentDescriptorKeys.g.cs` into `dotnet/Acacia/Shared`, and
  `Inspection/ComponentTypes.g.cs` into `dotnet/Acacia/Editor`. Writing
  first deletes generated `.cs` files under `Engine` except timeline output.

`--check` emits the same set in process, compares each byte for byte with
the committed file, and flags any `.g.cs` under the two C# folders that no
output names. It never writes. `--plugin-api` writes one plugin's
`PluginBindings` instead.

## Invariants and decisions

1. Composition depends only on descriptor stems, never on which source
   holds a file or on directory order, so a descriptor moving between
   crates changes no generated byte while its stem stays. One source per
   stem (`DuplicateDescriptor`).
2. `API_SOURCE_DIRS` is the only list of descriptor locations; its
   subdirectories, such as the timeline schema, are not descriptors.
3. Generated files are committed and never edited by hand; `--check`
   fails on any byte of drift or a stray generated `.g.cs`.
4. `ffi_retain.rs` names every export by its C symbol rather than a Rust
   path, so it cannot drift from the module tree. Managed imports resolve
   `acacia_ffi` against the host program image, so every export must
   survive dead-code elimination. Each entry carries the cfg of the runtime feature that builds its export: its package, or a name rule (`acacia_script_harness_*` needs `test-fixtures`; `acacia_script_harness_add_component` also `authoring`).
5. A type in one package module may not reference a type of another
   package module (`InvalidRustOwner`).
6. Managed components sharing a first C# base agree on whether they are
   enableable, because C# puts `Enabled` on that base.
7. Timeline schema errors abort before timeline C# is written, so
   `TrackBinders.g.cs` never follows a bad schema; warnings only print.
8. The JS bridge rejects a managed browser bootstrap whose ABI is not
   `WEB_MANAGED_ABI_VERSION`; `acacia-build` stamps the same constant into
   the bootstrap it writes.
9. The authored C# `Entity` carries the ABI descriptor’s single 64-bit
   field and serves both scripts and native calls.
10. A plugin's C, C# and Rust bindings all come from its one API file.

## Dependencies

- `acacia-api-desc` (component descriptor keys),
  `acacia-audio-plugin-api` (`AUDIO_PROCESSOR_ABI_VERSION`, which the
  browser bridge checks), `acacia-editor-protocol` (`RouteId`, `EditorHostErrorKind`),
  `acacia-ui-api` (the UI contract), `acacia-ui-style` under `ui`.
  Third-party: `serde`, `toml`, `thiserror`, `xxhash-rust`.
- Dependents: `acacia-build`, `acacia-editor-cli`, `acacia-audio-authoring-editor`,
  `acacia-audio-mixer-editor`, `acacia-audio-session-editor`.
- Generated-file readers include `crates/acacia-scripting-core/src/types.rs`,
  `crates/acacia-runtime/src/lib.rs`, `crates/acacia-material/src/pbr.rs` and
  `src/engine/builtin_fields.rs`, `crates/acacia-render3d/src/material_overrides.rs`,
  `crates/acacia-scripting-ffi/src/ffi/component_probe.rs` and
  `crates/acacia-audio-plugin-api/src/lib.rs`.

## Features

- `ui`: `emit_ui_properties` over `acacia-ui-style`. The binary requires it;
  `acacia-build` turns it on from its `acacia-ui` feature, so a build without
  UI leaves it out.

## Testing

- `src/tests/`: unit tests per module, with insta snapshots for the
  emitters. The `emit_web_bridge` tests run JS fixtures under node, and
  `generated_fixtures_match_their_api_files` checks the committed plugin
  bindings in `crates/acacia-dylib/tests/fixtures`.
- `tests/integration/`: `audio_processor_abi` (unix) compiles a C header
  against the `acacia-audio-plugin-api` layouts; `cli` (`ui`) exercises
  the `--timeline-input`/`--timeline-out` CLI entry point;
  `managed_abi_contract` checks the committed managed ABI against the
  descriptors and the retained exports.
- Steps: `breadth.acacia-bindgen` (`--features ui`, needs node),
  `fast.bindgen-consistency` (`--check`), `net.browser-bindings`
  (`emit_web_bridge`), `quality.managed-abi-contract`.

## Entry points

- The `acacia-bindgen` binary: `--api-root`, `--rust-out`, `--csharp-out`,
  `--header-out`, `--timeline-input` with `--timeline-out`; `--check`;
  `--plugin-api` with `--plugin-key` and `--plugin-out`.
- `just check bindgen` runs `--check`, then the `acacia-editor-routes`
  binary of `acacia-editor-cli`, which uses `emit_editor_routes` for
  `RouteIds.g.cs` and `EditorHostErrorKind.g.cs` under `dotnet/Acacia/Editor/`.
- `crates/acacia-build/src/build/web_bridge.rs` calls the web bridge
  emitters on `ApiModel::load_workspace`.
