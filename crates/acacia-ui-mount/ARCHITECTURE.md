# acacia-ui-mount

The mounted half of a UI document: what one canvas makes of a shared
compiled document, and the per-frame passes that style it, lay it out,
place its popups and answer where the pointer lands.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Declares the `UICanvas` and `TextRenderer` components and mounts each
  canvas's compiled document into a `MountedUiInstance` held in the
  `UiDocumentStore`.
- Resolves styles against each window's theme, settles container queries,
  lays out boxes through `taffy`, shapes text and fills the glyph atlas.
- Keeps focus, scroll offsets, popups, screens, selection and control
  state, and stages semantic actions into the engine event queue.
- Answers hit tests and canvas coordinates for the pointer and for the
  typed presentation surface scripts use.
- Derives the semantic tree, publishes it to the platform, and
  captures presentation snapshots across the editor play boundary.
- Holds the per-node geometry cache `acacia-ui-draw` fills and replays.

## Layout

| Module | Responsibility |
|---|---|
| `src/canvas.rs`, `src/canvas_state.rs` | `UICanvas`, `UICanvasMount`, render and scale modes, document and font assets |
| `src/mounted.rs`, `src/mounted/` | `MountedUiInstance`, `MountedNode`, `MountedDom`, `PartStyles`, collections, selection, style storage |
| `src/presentation.rs`, `src/presentation/` | typed reads and writes of one element's facets |
| `src/systems/canvas_sync.rs`, `src/systems/mount.rs` | mounting canvases, canvases mounted at a host element |
| `src/systems/style.rs`, `src/containers.rs` | CSS load, restyle, style resolution, container settling |
| `src/systems/layout.rs`, `src/systems/inline_layout.rs`, `src/systems/text.rs` | box layout, inline flow, shaping and glyph UVs |
| `src/systems/focus.rs`, `src/systems/scroll.rs`, `src/systems/controls.rs` | focus scopes, scroll offsets, `::-acacia-scrollbar*` part styles, native control behaviour, the `summary` marker, `::details-content` fill, select `::picker-icon`, option `::checkmark` and slider and progress `::slider-*` parts |
| `src/systems/hit_test.rs`, `src/systems/coordinates.rs`, `src/systems/geometry.rs` | window-to-canvas mapping, box hits, shared box geometry |
| `src/popup.rs`, `src/systems/popup.rs` | `UiPopupLayer`, popup state and placement |
| `src/mounted/tooltip.rs` | the internal hint popover an element's `title` shows |
| `src/screen_flow.rs` | `UiScreenStack` over the input context stack |
| `src/semantics.rs`, `src/systems/semantics.rs`, `src/systems/accessibility.rs` | `UiSemanticTree` and its platform publish |
| `src/action_events.rs`, `src/audio_cue.rs` | `UiActionSink`, `UiActionQueueExt`, audio cue dispatch |
| `src/packages.rs`, `src/extension.rs`, `src/extension/` | `UiPackageRegistry`, package elements and their extensions |
| `src/element_image.rs` | render and runtime textures shown as element images |
| `src/geometry_cache.rs` | `GeometryCache`, `NodeGeometry`, `BackgroundLayerGeometry` |
| `src/snapshot.rs`, `src/snapshot/` | `capture` and `restore` of presentation state |
| `src/inspection.rs` | live tree, layout and computed style inspection |
| `src/systems/motion.rs`, `src/systems/surface.rs` | frame requests while moving, layout for a frame drawn without an update |

## Key types

- `MountedUiInstance`: one canvas's computed styles, per-part style table
  (`PartStyles`, without taffy layout nodes), dirty flags, layout
  nodes, control state, runtime text and overrides.
- `UiDocumentStore`: the mounted instance of every canvas in a world.
- `UICanvas` / `UICanvasMount`: a canvas and its optional mount at an
  element of a host canvas, refused with `UiCanvasMountRefusal`.
- `UiPackageRegistry`: the packages this runtime was assembled with.
- `UiPopupLayer`, `UiScreenStack`, `UiSemanticTree`, `GeometryCache`.

## Flow

1. `LateUpdate`, before style: `ui_canvas_sync_system` mounts canvases,
   then extensions, script commands, popup state, prompts and CSS loads
   run against the settled mount.
2. `ui_style_resolution_system` resolves computed styles.
3. After style: fonts, `ui_layout_system`, `ui_text_shaping_system` and
   `ui_popup_placement_system`.
4. After cursor sync: semantics, the accessibility publish, audio cues
   and `ui_motion_frame_system`.
5. `PreRender`: `ui_surface_layout_system` and `ui_element_image_system`
   run before `acacia-ui-draw` paints.

## Invariants and decisions

1. A `CompiledUiDocument` is shared and never written; the
   `MountedUiInstance` is the only half anything mutates, so two
   canvases mounting one document hover, scroll and restyle apart.
2. The presentation surface never changes topology: an element the
   author did not write cannot be reached, created or deleted, and
   every refusal comes from the closed `UiCommandError` set.
3. A document that needs a package, schema version or extension this
   runtime lacks is refused whole (`UiPackageRefusal`). A package gets
   `UiElementId` handles once, at mount, and a handle from an earlier
   mount is refused.
4. A popup is a projection: the layer holds node indices, the subgraph
   is never copied or reparented, and its elements keep their
   identities.
5. Focus is one element per window. A `modal` focus scope keeps focus
   inside itself, and how focus arrived (`UiFocusModality`) is kept
   apart from where it is.
6. Every scroll offset comes from `src/systems/scroll.rs` and stays
   within the box's content extent minus its viewport. A virtual list's
   block extent is the reach of all its rows plus its block-end inset,
   never the rows it has laid out, so the list's own clamp and the
   scroll area agree on where it ends.
7. The pointer and the presentation surface share one hit test: a box
   is hit where it is drawn, inside every clip above it.
8. Container queries settle by repeated layout passes; a document whose
   rules never settle is reported, not cut off by an iteration cap.
9. The semantic tree is derived from the document and mounted state,
   with the same `display` and `visibility` gate as paint and hit
   testing.
10. Paint never samples an element's render texture directly: it is
    copied once a frame before paint and paint reads the copy.
11. An element with a non-empty `title` owns one internal
    `popover="hint"` node under the document root, created by the
    instance rather than the presentation surface. It is styled as the
    element's `::-acacia-tooltip` and inherits from the element, it is
    anchored to the element, no selector counts it among the root's
    children, and it raises no `toggle`.
12. A part is resolved into `PartStyles` and drawn by the code that
    owns its element, never laid out: `summary::marker` is drawn in
    the start padding the UA sheet gives a `summary`, and
    `details::details-content` paints over the open body below the
    summary, so neither moves a box. A select draws `::picker-icon` as
    its arrow, and an option of a `base-select` select draws
    `::checkmark` in its start padding while selected. A range input
    and a progress bar draw `::slider-track` and `::slider-fill` over
    their own box, and a range input its `::slider-thumb` at the value.
13. A select written with a leading `button` shows that button and
    draws no label of its own; the button is no control, and a
    `selectedcontent` inside it is rewritten with the selected labels
    whenever the selection changes.
14. An immediate write over an immediate override of the same longhand
    is written into the stored declaration, and a motion sample of a
    position reaches it as a canonical value, so a layer list moved
    every frame allocates nothing after its first write.
15. `stylesheets` is the cascade in tree order: the inline runs split
    at each stylesheet link, and each link's sheet at its place, where a
    reload replaces it; a loaded sheet no link places follows them all.

## Dependencies

- `acacia-ui-api` (with `ecs`), `acacia-ui-core`, `acacia-ui-style`,
  `acacia-ui-layout`, `acacia-ui-text`, `acacia-ui-controls`,
  `acacia-ui-paint`; `acacia-app`, `acacia-ecs`, `acacia-events`,
  `acacia-window`, `acacia-node`, `acacia-loader`, `acacia-binary`,
  `acacia-gpu`, `acacia-rhi`, `acacia-api-desc`, `acacia-core`,
  `acacia-curve`, `acacia-value`; `taffy`, `glam`, `postcard`, `serde`,
  `tracing`, `uuid`.
- Must not depend on `acacia-editor`, `acacia-editor-host` or
  `acacia-editor-app` (`runtime_facing_crates_exclude_the_editor` in
  `dependency_contract`).
- Dependents: `acacia-ui`, `acacia-ui-draw`, `acacia-ui-input`,
  `acacia-ui-script`, `acacia-ui-ffi`, `acacia-ui-editor`; also
  `acacia-runtime`, `acacia-tween`, `acacia-vfx`, `acacia-video`,
  `acacia-graph-view-ui`, `acacia-editor-host`, `acacia-editor-app` and
  several editor crates.

## Features

- `authoring`: turns on the `authoring` features of `acacia-api-desc`,
  `acacia-binary` and `acacia-node`; turned on by `acacia-ui`'s
  `authoring`.
- `test-support`: exposes `test_support` (compile helpers, value
  builders, work counters) with `acacia-ui-compiler` and
  `acacia-ui-style/test-support`; turned on by the `test-support`
  features of `acacia-ui`, `acacia-ui-draw` and `acacia-ui-input`, and
  by dev-dependencies of UI and editor crates.

## Testing

- `src/tests/systems/`: one file per pass or concern (focus, scrolling,
  wheel chaining, scrollbars, popups, container and media queries, inline
  flow, pointer, semantics, screen flow and more).
- `src/tests/systems/controls/`: control values and ranges, with
  `radio_groups.rs` for which radios a press answers for and
  `field_lines.rs` for where a text field puts its lines, caret and hits.
- `src/tests/mounted/`, `src/tests/presentation/`, `src/tests/popup/`,
  `src/tests/snapshot/`, `src/tests/extension/`, `src/tests/packages/`.
- Steps: `breadth.acacia-ui-mount`, and
  `viewport.canvas-pointer-mapping` for
  `scaled_overlay_pointer_maps_viewport_position_to_canvas_layout`.

## Entry points

- The mount, style, layout, popup, semantics and frame systems,
  scheduled by `crates/acacia-ui/src/plugin.rs`, which also calls
  `register_canvas_components`.
- `snapshot::capture` and `snapshot::restore`, called from
  `crates/acacia-ui-editor/src/play.rs` and
  `crates/acacia-ui-editor/src/world_view/world_loading.rs`.
