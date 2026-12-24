# acacia-editor-rs

The Rust editor extension SDK: the traits, attribute macros and session
an editor extension is written against, the ABI a compiled editor image
exports, and the loader the editor host uses to run that image.

Package: none. Zone: runtime.

## Responsibilities

- Gives extension authors editor windows, overlays, settings pages,
  component editors, field drawers, viewport tools, gizmos, handles,
  curve editors, asset postprocessors, preview providers, build
  processors and routes, each declared through an attribute from
  `acacia_script_rs::script::editor` and registered in a linkme slice.
- Runs those extensions in an `EditorPluginSession`: lifecycle hooks,
  events, commands, previews, processors, tools and route calls, with host
  requests going back through a callback.
- Exports an editor image's entry points (`export_editor_plugin!`) and
  serves them over the two-phase byte exchange (`native::dispatch`).
- Loads such an image in the host (`LoadedEditorImage`, feature `host`),
  or runs linked package editors in process (`LinkedEditorSession`,
  `LinkedEditors`).
- Embeds package editor assets as `package://<package>/<path>`
  (`package_asset!`).

## Layout

| Module | Responsibility |
|---|---|
| crate root | Re-exports, `declarations`, and the `__private` items the macros expand to |
| `window`, `window_state`, `panels`, `gui` | Editor windows, overlays, settings pages, their DOM `Document`/`Element` GUI (`EditorGui`, `EditorDomOp`, `EditorDrawItem`, `EditorImage`) and saved window state |
| `inspectors`, `curve` | Component editors, field drawers, `PropertyValue`, curve editing |
| `tool`, `viewport`, `gizmos`, `handles` | Viewport tools, `SnapSettings`, gizmo drawing and handle interaction |
| `session`, `session_error` | `EditorPluginSession` and `EditorSessionError`; `src/session/` holds commands, previews, processors and tools |
| `linked`, `linked_editors`, `plugins` | In-process sessions and the plugin scope a session runs |
| `native` | `HostRequest`, `GuiTarget`, `ABI_VERSION`, `export_editor_plugin!`, `dispatch` |
| `host` | `LoadedEditorImage`, `EditorHostCallback` |
| `routes`, `assets`, `build`, `context`, `lighting`, `persistence` | `#[route]`, `RouteSchema` and the running invocations, `AssetPostprocessor`, `BuildProcessor` and `BuildPipeline`, `EditorContext` and events, `EditorLighting`, `OptionsSection`/`SaveBrowserEntry`/`OptionsProjectSettings`/`SaveBrowser` |
| `package_assets`, `graph_schemas`, `graphs` | Embedded package assets; graph schemas, live adapters, preview providers, and `GraphEditor`/`GraphSessionHandle` session API behind `graph` |
| `src/engine.rs` | Engine-only helpers (`editor_event_data`, `new_editor_event`, `replace_element_draw_list`) and sealed inspector value traits (`InspectorValueSeal`, `InspectorWriteValueSeal`) |
| `src/script.rs` | Explicit opt-in script API re-exports closed over script and std/glam types |

## Key types

- `EditorPluginSession`: one running set of extensions, created with the
  function that answers host requests.
- `LoadedEditorImage`: a loaded editor library checked against
  `ABI_VERSION` before the host calls another entry point. It owns one
  session from `initialize` to `shutdown`.
- `EditorWindow`, `ComponentEditor`, `FieldDrawer`, `EditorTool`: the
  main traits an extension implements.

## Invariants and decisions

1. An editor image holds editor code only: `declarations` fails when game
   script callbacks are linked in.
2. A loaded image owns at most one session and stays on the thread that
   loaded it.
3. Every image crossing is a bounded byte exchange checked by
   `valid_exchange_buffers`, and panics are caught before they reach the
   host.
4. A separately compiled image asks the editor for plugin functions by
   name (`HostRequest::PluginFunction`) instead of linking them.
5. A linked session runs only the plugins its project enables, though
   every linked plugin is compiled in.
6. Attribute misuse fails at compile time; the trybuild fixtures in
   `tests/fixtures/` pin those diagnostics.
7. `EditorGui::document` is `Ok(None)` while the editor has mounted no
   canvas for the GUI (before the first mount, and after a remount clears
   the old one) and `Err` only for a real failure, such as a retired
   owner. Callers treat `None` as not up yet and try again on a later
   update.
8. `EditorHandles` draws in the editor theme's viewport colors, the same
   values as `dotnet/Acacia/Editor/Viewports/EditorHandles.cs`: the axis colors and the
   accent, each moved 35% toward white in oklab while hovered, and the
   text color while dragged. An `EditorGizmos` shape drawn without a
   color takes that text color, as in C#'s `EditorGizmos`.
9. A component editor or field drawer edits several selected nodes only
   when its `supports_multi_edit` says so. `declarations` and the linked
   declarations ask a default value of each type and write the answer as
   the declaration's `supportsMultiEdit`. An Inspector section lists its
   nodes primary first (`show` refuses one that does not), and
   `FieldHandle::set_value` writes all of them in one route call.
10. Engine-side APIs return typed `<Subject>Error` enums derived with
    `thiserror`, while author-implemented extension traits and action
    callbacks return `Result<_, Box<dyn std::error::Error + Send + Sync>>`
    so extensions can propagate any error type with `?`.

## Dependencies

- `acacia-asset` (`RuntimeRole` of a build profile), `acacia-editor-protocol`, `acacia-ffi-abi`, `acacia-script-manifest`,
  `acacia-scripting-tools`, `acacia-ui-api`, `acacia-value`,
  `acacia-binary`, `acacia-core`, `acacia-input-core`, `glam`,
  `schemars`, `thiserror`; optional `acacia-script-rs`, `acacia-script-host`, `acacia-tree`, `acacia-dylib`
  and `acacia-graph`.
- Dependents: `acacia` (feature `editor`), `acacia-editor-host` (feature `host`), `acacia-editor-app`,
  `acacia-editor-ui`, the package editor crates and
  `acacia-package-editor-fixture`.

## Features

- `plugin` (default): the extension SDK and image exports, through
  `acacia-script-rs/plugin` and `acacia-script-host/plugin`.
- `graph`: graph schemas, live adapters, node preview providers,
  and the `GraphEditor` / `GraphSessionHandle` session API.
- `host`: `LoadedEditorImage`, through `acacia-dylib/library`.

## Testing

- `src/tests/`: sessions, hooks, events, windows, panels, inspectors,
  curves, gizmos, handles, previews, processors, native exports and
  trybuild diagnostics.
- `tests/integration/routes.rs`: declared routes end to end.
- Steps: `breadth.acacia-editor-rs`, `fast.editor-rs-tests` (all
  features).

## Entry points

- The attribute macros re-exported from `acacia_script_rs::script::editor`, such
  as `editor_window`, `editor_tool` and `component_editor`.
- `export_editor_plugin!` in an editor image crate.
- `LoadedEditorImage::load` in the host.
- `script`: opt-in script surface re-exporting editor extension traits, GUI, handle, protocol, error and sealed inspector value types; the facade's `editor` feature composes it into `acacia::editor` and its submodules, one per `Acacia.Editor` namespace.
- `engine`: cross-crate engine plumbing not re-exported by the facade.
