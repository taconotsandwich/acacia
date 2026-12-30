# acacia-audio-spatial-editor

The spatial audio editor: the Spatial Audio window, the surface material
and reflection settings panels, the scene view tool that draws and drags
spatial components, the World View guide of the selected sources' ranges,
and the room and portal checks of the open world.

Package: `acacia-audio`. Zone: tooling.

## Responsibilities

- Owns the `acacia-audio.spatial` window and tool, the panels of the
  `acacia.audio.audiosurfacematerial` and
  `acacia.audio.audioreflectsettings` documents, the reflection settings
  document check, and the `AudioRoom` and `AudioPortal` diagnostics.
- Reads and writes the open world only through editor routes
  (`EDITOR_SESSION_INSPECTOR_INSPECT`, `EDITOR_SESSION_INSPECTOR_SET_VALUE` and the
  world node routes), never through the world itself. The World View guide
  only reads the World View's own world.
- Holds no document machinery: the deck, panel host, checks and asset
  lookups come from `acacia-audio-session-editor`.

## Layout

| Module | Responsibility |
|---|---|
| `spatial::window` | `SpatialWindow`: the hub (create a material, open the reflection settings, check the world) over a `DocumentDeck` |
| `spatial::material`, `spatial::reflect` | The two document panels through `audio_panel!`; `reflect` also registers its `document_check!` against `AudioReflectSettings::validate` |
| `spatial::tool`, `spatial::gizmo`, `spatial::handle` | The `#[editor_tool]` `SpatialTool`; `Gizmo` shapes and handles per component; `Handle::to_tool_handle` and `Handle::evaluate` convert declarative handle payloads into `FieldValue`s |
| `spatial::source`, `spatial::emitter`, `spatial::room` | Handles of 2D and 3D sources, gizmos of listeners, of `MultiPositionEmitter` positions, and of rooms and portals over their `Zone2D` or `Zone3D` bounds |
| `spatial::world_view` | `SourceRanges`, the World View guide of the selected sources' ranges, and the stage that registers the source components with the World View |
| `spatial::paths` | Acoustic paths from the selected source to each listener, through `RoomGraph2D` or `RoomGraph3D` |
| `spatial::diagnostics` | `diagnose_open_world`, `SpatialDiagnostic` and its kinds, and the report the hub prints |
| `spatial::scene`, `spatial::fields`, `spatial::geometry` | Route calls to the open world; `Fields`, a component's values by path; `Pose`, `Pose2D`, `WorldPose` |
| `editor-assets/spatial/` | The window and panel documents and the tool icon, compiled by `build.rs` |

## Key types

- `SpatialWindow`: the public window; `acacia-audio-workspace-editor`
  opens it from the audio hub.
- `SpatialTool`: the scene view tool; emits declarative `ToolHandle`s in
  `on_draw` and writes live edits in `on_handle` inside the host drag scope.
- `Handle` and `Drag`: one draggable handle, its field path, its
  declarative `ToolHandle`, and world-position evaluation (distance, cone
  angle, point, or an `acacia-zone-editor` zone handle).
- `Selected`, `Attached`, `WorldNode`: the node the tool works on and the
  components it holds, as `EDITOR_SESSION_INSPECTOR_INSPECT` returns them.
- `SpatialDiagnostic`, `SpatialDiagnosticKind`,
  `SpatialDiagnosticSeverity`, `SpatialRoomDimension`,
  `SpatialDiagnosticsError`: the public result and error of
  `diagnose_open_world`.

## Flow

1. `on_draw` reads the active node with `scene::selected`, builds a
   `Gizmo` per attached component with `gizmo::of_world`, draws its
   shapes and emits its declarative `ToolHandle`s, then adds the acoustic
   paths from a source to every listener.
2. Whatever tool is active, the World View draws `SourceRanges` with the
   other guides: every selected source's near and far distances and cone,
   3D sources in the 3D view and 2D sources in the 2D view.
3. The host drives handle picking, styling, snapping and undo scopes;
   `on_handle` writes live edits through `scene::set_value` on `Changed`
   (one undo step on `Ended`, rollback on `Cancelled`).
4. A panel edit stages the authored struct into the document through its
   `PanelHost`; the deck saves it. The material panel's assign button
   writes the asset reference into the selected node's `AudioRoom` or
   `AudioSurface` field.

## Invariants and decisions

1. A drag writes live on `Changed` through the same route as the
   Inspector's rows, inside the host's abortable drag undo scope, so both
   give one value and one undo step on release (and clean rollback on
   cancel).
2. Each `Drag` clamps its field inside its authored bounds and leaves the
   bounding fields alone; crossed bounds resolve to the upper one.
3. Room and portal bounds come from the node's co-located enabled
   `Zone2D` or `Zone3D`, drawn and dragged with `acacia-zone-editor`'s
   gizmos and handles. A node with both zones enabled is a conflict: paths
   skip it and the diagnostics report it.
4. Panels edit an authored mirror (`f64` fields) instead of the runtime
   types, whose `f32` values would widen into the file; the runtime
   validators still check the document.
5. A project has one reflection settings document, at
   `AudioReflectSettings::DOCUMENT_PATH`; the hub opens it or creates it.
6. A dropped float keeps the digits a person would type (`decimal`), not
   the rounding error of a plain widening.
7. Listener, emitter and path gizmos draw in the editor theme's viewport
   colors, written as bytes (`geometry::srgb`): the tool draws through
   editor routes, not the theme. The range guide takes
   `WorldViewInfo::palette`: a source's near distance and inner cone in
   the info color at 0.9 opacity, its far distance and outer cone at
   0.45, one logical pixel wide, only while the audio gizmo group shows.
8. The World View loads only the components its app registers, so the
   guide's stage registers `AudioSource3D` and `AudioSource2D` and their
   descriptors; the audio icons on sources need them too.

## Dependencies

- `acacia-audio-session-editor` for the document deck, panels, checks
  and host lookups; `acacia-audio` for the runtime documents and room
  graphs; `acacia-zone` and `acacia-zone-editor` for zone shapes and
  their gizmos; `acacia-editor-rs`, `acacia-editor-protocol`,
  `acacia-script-rs`, `acacia-ui-api` and `acacia-value` for the window,
  tool and routes; `acacia-core`, `glam`, `serde`, `serde_json`,
  `thiserror`. `acacia-editor-build` builds the assets. With `world-view`,
  `acacia-editor-host`, `acacia-editor-theme`, `acacia-app`, `acacia-ecs`
  and `acacia-node` for the guide and stage.
- Must not depend on `acacia-editor-app` (`nothing_depends_on_the_editor_app`
  in `crates/acacia-dev-policy/tests/integration/dependency_contract.rs`)
  or `acacia-audio-workspace-editor` (a cycle).
- Dependents: `acacia-audio-workspace-editor` and `acacia-editor-app`.

## Features

- `shell` (default): every module and dependency above but the guide;
  without it the crate is an empty `register`.
- `world-view` (default): the range guide and its stage; implies `shell`.
- `dimension-2d`, `dimension-3d` (default): turn on the matching
  `acacia-audio` dimension and build the 2D or 3D half of `spatial::paths`
  and `spatial::world_view`.

## Testing

- `src/tests/spatial.rs` and `src/tests/spatial/` test gizmos, handles,
  materials, reflections, rooms, diagnostics, the range guide through
  `WorldViewExtension::draw_guides` and, with both dimensions, paths, as
  pure functions without an editor, and drive `SpatialWindow`
  through the shared `acacia-audio-session-editor` `Editor` harness
  (`src/lib.rs`).
- The window and tool against a running editor are tested in
  `acacia-editor-app` (`audio_authoring::audio_spatial::`).
- Steps: `breadth.acacia-audio-spatial-editor`,
  `breadth.acacia-audio-spatial-editor.doc`, and
  `breadth.acacia-editor-app.audio-spatial`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  with `editor-package-acacia-audio`, adds the two panels, the
  reflection settings check, the `GizmoIconComponent` entries that mark
  2D and 3D sources with the scene view's audio icon and, with
  `world-view`, the guide's stage and extension to the `EditorRegistry`.
- `#[editor_window]` on `SpatialWindow` and `#[editor_tool]` on
  `SpatialTool`, and each `package_asset!`, register through `linkme` in
  `acacia-script-rs` when the crate is linked.
- `diagnose_open_world` and the re-exported diagnostic types.
