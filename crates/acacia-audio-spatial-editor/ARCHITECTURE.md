# acacia-audio-spatial-editor

The spatial audio editor: the Spatial Audio window, the surface material
and reflection settings panels, the scene view tool that draws and drags
spatial components, and the room and portal checks of the open world.

Package: `acacia-audio`. Zone: tooling.

## Responsibilities

- Owns the `acacia-audio.spatial` window and tool, the panels of the
  `acacia.audio.audiosurfacematerial` and
  `acacia.audio.audioreflectsettings` documents, the reflection settings
  document check, and the `AudioRoom` and `AudioPortal` diagnostics.
- Reads and writes the open world only through editor routes
  (`INSPECTION_INSPECTOR_INSPECT`, `INSPECTION_INSPECTOR_SET_VALUE` and the
  world node routes), never through the world itself.
- Holds no document machinery: the deck, panel host, checks and asset
  lookups come from `acacia-audio-session-editor`.

## Layout

| Module | Responsibility |
|---|---|
| `spatial::window` | `SpatialWindow`: the hub (create a material, open the reflection settings, check the world) over a `DocumentDeck` |
| `spatial::material`, `spatial::reflect` | The two document panels through `audio_panel!`; `reflect` also registers its `document_check!` against `AudioReflectSettings::validate` |
| `spatial::tool`, `spatial::gizmo`, `spatial::handle` | The `#[editor_tool]` `SpatialTool`; `Gizmo` shapes and handles per component; `Drag` and `pick` turn a pointer ray into a `FieldValue` |
| `spatial::source`, `spatial::emitter`, `spatial::room` | Gizmos of 2D and 3D sources and listeners, of `MultiPositionEmitter` positions, and of rooms and portals over their `Zone2D` or `Zone3D` bounds |
| `spatial::paths` | Acoustic paths from the selected source to each listener, through `RoomGraph2D` or `RoomGraph3D` |
| `spatial::diagnostics` | `diagnose_open_world`, `SpatialDiagnostic` and its kinds, and the report the hub prints |
| `spatial::scene`, `spatial::fields`, `spatial::geometry` | Route calls to the open world; `Fields`, a component's values by path; `Ray`, `Pose`, `Pose2D`, `WorldPose` |
| `editor-assets/spatial/` | The window and panel documents and the tool icon, compiled by `build.rs` |

## Key types

- `SpatialWindow`: the public window; `acacia-audio-workspace-editor`
  opens it from the audio hub.
- `SpatialTool`: the scene view half. It keeps one `Grab` (node, handle,
  latest value) between pointer down and up.
- `Handle` and `Drag`: one draggable point, the component field path it
  writes, and how a ray becomes that value (distance, cone angle, point,
  or a `acacia-zone-editor` zone handle).
- `Selected`, `Attached`, `WorldNode`: the node the tool works on and the
  components it holds, as `INSPECTION_INSPECTOR_INSPECT` returns them.
- `SpatialDiagnostic`, `SpatialDiagnosticKind`,
  `SpatialDiagnosticSeverity`, `SpatialRoomDimension`: the public result
  of `diagnose_open_world`.

## Flow

1. `on_draw` reads the active node with `scene::selected`, builds a
   `Gizmo` per attached component with `gizmo::of_world`, draws its
   shapes and a cross per handle, then adds the acoustic paths from a
   source to every listener.
2. Pointer down picks the nearest handle within reach of the ray; drag
   updates the grabbed value, which the gizmos show as a preview; pointer
   up writes that one field through `scene::set_value`.
3. A panel edit stages the authored struct into the document through its
   `PanelHost`; the deck saves it. The material panel's assign button
   writes the asset reference into the selected node's `AudioRoom` or
   `AudioSurface` field.

## Invariants and decisions

1. A drag writes once, on release: an undo group cannot span pointer
   events, so the value only previews while the pointer moves. The tool
   writes through the same route as the Inspector's rows, so both give
   one value and one undo step.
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
7. Source, listener, emitter and path gizmos draw in the editor theme's
   viewport colors, written as bytes (`geometry::srgb`) since the crate
   does not depend on the theme: a source's near distance and inner cone
   in the info color at 0.9 opacity, its far distance and outer cone at
   0.45, handles in the text color.

## Dependencies

- `acacia-audio-session-editor` for the document deck, panels, checks
  and host lookups; `acacia-audio` for the runtime documents and room
  graphs; `acacia-zone` and `acacia-zone-editor` for zone shapes and
  their gizmos; `acacia-editor-rs`, `acacia-editor-protocol` and
  `acacia-script-rs` for the window, tool and routes; `acacia-core`,
  `glam`, `serde`, `serde_json`. `acacia-editor-build` builds the assets.
- Must not depend on `acacia-editor-app` (`nothing_depends_on_the_editor_app`
  in `crates/acacia-dev-policy/tests/integration/dependency_contract.rs`)
  or `acacia-audio-workspace-editor` (a cycle).
- Dependents: `acacia-audio-workspace-editor` and `acacia-editor-app`.

## Features

- `shell` (default): every module and dependency above; without it the
  crate is an empty `register`.
- `dimension-2d`, `dimension-3d` (default): turn on the matching
  `acacia-audio` dimension and build the 2D or 3D half of `spatial::paths`.

## Testing

- `src/tests/spatial.rs` and `src/tests/spatial/` test gizmos, handles,
  materials, reflections, rooms, diagnostics and, with both dimensions,
  paths, as pure functions without an editor, and drive `SpatialWindow`
  through the shared `acacia-audio-session-editor` `Editor` harness
  (`src/lib.rs`).
- The window and tool against a running editor are tested in
  `acacia-audio-workspace-editor` (`audio_authoring::audio_spatial::`).
- Steps: `breadth.acacia-audio-spatial-editor`,
  `breadth.acacia-audio-spatial-editor.doc`, and
  `breadth.acacia-audio-workspace-editor.audio-spatial`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  with `editor-package-acacia-audio`, adds the two panels, the
  reflection settings check and the `GizmoIconComponent` entries that
  mark 2D and 3D sources with the scene view's audio icon to the
  `EditorRegistry`.
- `#[editor_window]` on `SpatialWindow` and `#[editor_tool]` on
  `SpatialTool`, and each `package_asset!`, register through `linkme` in
  `acacia-script-rs` when the crate is linked.
- `diagnose_open_world` and the re-exported diagnostic types.
