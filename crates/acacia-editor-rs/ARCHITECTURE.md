# acacia-editor-rs

The engine's internal Rust editor SDK: the traits, attribute macros and
session the engine package editors and the editor's own UI are written
against, and the in-process session the editor runs them with. Projects
extend the editor in C# alone, so nothing here is a public API and it
changes with the editor.

Package: none. Zone: tooling.

## Responsibilities

- Gives extension authors editor windows, overlays, settings pages,
  component editors, field drawers, viewport tools, gizmos, handles,
  curve editors, asset postprocessors, preview providers, build
  processors and routes, each declared through an attribute the crate
  root re-exports from `acacia-script-rs-derive` and registered in a
  linkme slice.
- Runs those extensions in an `EditorPluginSession`: lifecycle hooks,
  events (reporting subscribed event kinds via `subscribed_events`),
  commands, previews, processors, tools and route calls, with host
  requests going back through a callback.
- Runs the linked package editors in process (`LinkedEditorSession`,
  `LinkedEditors`).
- Embeds package editor assets as `package://<package>/<path>`
  (`package_asset!`).

## Layout

| Module | Responsibility |
|---|---|
| crate root | Re-exports, the editor attributes among them, and the `__private` items the macros expand to |
| `window`, `window_state`, `panels`, `gui` | Editor windows, overlays, settings pages, their DOM `Document`/`Element` GUI (`EditorGui`, `EditorDomOp`, `EditorTextUnit` (what its text positions count), `EditorDrawItem`, `EditorElementImage`) and saved window state |
| `inspectors`, `curve` | Component editors, field drawers, `PropertyValue`, curve editing |
| `tool`, `viewport`, `gizmos` | Viewport tools (`EditorTool`, `ToolDrawContext`, declarative `ToolHandle` / `ToolHandleEvent`), `SnapSettings`, and gizmo drawing (`EditorGizmos`, `GizmoMarkerShape`, `GizmoDepthMode`) |
| `session`, `session_error` | `EditorPluginSession` and `EditorSessionError`; `src/session/` holds commands, previews, processors (requiring a single `processor` type-name selector per invocation), and tools |
| `linked`, `linked_editors`, `plugins` | In-process sessions (`CodeLoadReason`, `CodeUnloadReason`, `LinkedEditors`, `LinkedEditorSession`) and the plugin scope a session runs |
| `native` | `HostRequest`, `GuiTarget`, `PresentationOperation`: what a linked session asks of the editor; `EditorDomOp`, `SavedWindow` |
| `routes`, `assets`, `build`, `context`, `lighting`, `persistence` | `#[route]`, `RouteSchema` and the running invocations, `AssetPostprocessor`, `BuildProcessor` and `BuildPipeline`, `EditorContext` and events, `EditorJobStart` and `EditorLighting`, `OptionsSection`/`SaveBrowserEntry`/`OptionsProjectSettings`/`SaveBrowser` |
| `package_assets`, `graph_schemas`, `graphs` | Embedded package assets; graph schemas, live adapters, preview providers, and `GraphEditor`/`GraphSessionHandle` session API behind `graph` |
| `src/engine.rs` | Engine-only helpers (`editor_event_data`, `new_editor_event`, `replace_element_draw_list`) and sealed inspector value traits (`InspectorValueSeal`, `InspectorWriteValueSeal`) |

## Key types

- `EditorPluginSession`: one running set of extensions, created with the
  function that answers host requests.
- `LinkedEditorSession`: the package editors linked into the editor, as
  `LinkedEditors` the host runs them.
- `EditorWindow`, `ComponentEditor`, `FieldDrawer`, `EditorTool`: the
  main traits an extension implements.

## Invariants and decisions

1. A linked session runs only the plugins its project enables, though
   every linked plugin is compiled in.
2. Attribute misuse fails at compile time; the trybuild fixtures in
   `tests/fixtures/` pin those diagnostics.
3. `EditorGui::document` is `Ok(None)` while the editor has mounted no
   canvas for the GUI (before the first mount, and after a remount clears
   the old one) and `Err` only for a real failure, such as a retired
   owner. Callers treat `None` as not up yet and try again on a later
   update, or register `EditorGui::on_mounted` (`InspectorGui::on_mounted`)
   to populate the DOM when a new canvas mounts.
4. Declarative tool handles emitted through `ToolDrawContext::handle`
   are validated for finite coordinates and unique ids per draw; the host
   draws them with the editor theme and delivers `ToolHandleEvent` to
   `EditorTool::on_handle`. An `EditorGizmos` shape drawn without a color
   takes the editor theme's text color, as in C#'s `EditorGizmos`.
5. A component editor or field drawer edits several selected nodes only
   when its attribute declares `supports_multi_edit = true`. Declarations
   read that flag without constructing a default value. An Inspector section
   lists its nodes primary first (`show` refuses one that does not), and
   `FieldHandle::set_value` writes all of them in one route call.
6. Engine-side APIs return typed `<Subject>Error` enums derived with
   `thiserror` (`EditorContextError::HostRejected` keeps
   `acacia_editor_protocol::EditorHostErrorKind` and the host message),
   while author-implemented extension traits and action callbacks return
   `Result<_, Box<dyn std::error::Error + Send + Sync>>` so extensions
   can propagate any error type with `?`.
7. Strict saved-field restoration (`restore_window`) rolls back fields
   and reports `WindowStateError::Tree` on schema mismatch; `Windows`
   records a warning naming the window and failing path and reopens the
   window with its defaults, while non-recoverable restore errors
   (`DuplicateId`, construction, rollback or non-tree errors) fail
   without opening.

## Dependencies

- `acacia-editor-protocol`, `acacia-script-manifest`,
  `acacia-scripting-tools`, `acacia-ui-api`, `acacia-value`,
  `acacia-binary`, `acacia-core`, `acacia-input-core`, `glam`,
  `schemars`, `thiserror`; optional `acacia-script-rs`, `acacia-script-rs-derive`, `acacia-script-host`,
  `acacia-tree` and `acacia-graph`.
- Dependents: `acacia-editor-host`, `acacia-editor-app`,
  `acacia-editor-ui`, the package editor crates and
  `acacia-package-editor-fixture`. The `acacia` facade does not name it.

## Features

- `plugin` (default): the extension SDK, through
  `acacia-script-rs/plugin`, `acacia-script-rs-derive` and
  `acacia-script-host/plugin`.
- `graph`: graph schemas, live adapters, node preview providers,
  and the `GraphEditor` / `GraphSessionHandle` session API.

## Testing

- `src/tests/`: sessions, hooks, events, windows, panels, inspectors,
  curves, gizmos, handles, previews, processors, linked sessions and
  trybuild diagnostics.
- `tests/integration/routes.rs`: declared routes end to end.
- Steps: `breadth.acacia-editor-rs`, `fast.editor-rs-tests` (all
  features).

## Entry points

- The attribute macros at the crate root, such as `editor_window`,
  `editor_tool`, `component_editor`, `menu_item` and the code and
  play-mode hooks.
- `engine`: cross-crate engine plumbing not re-exported by the facade.
