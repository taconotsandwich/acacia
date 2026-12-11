# acacia-ui-mount

The mounted half of a UI document: what one canvas makes of a shared
compiled document, and the per-frame passes that style it, lay it out,
place its popups and answer where the pointer lands.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Declares `UICanvas` and `TextRenderer`, mounting each compiled document
  as a `MountedUiInstance` in `UiDocumentStore`.
- Resolves styles against window themes, settles container queries, lays
  out boxes through `taffy`, shapes text and fills the glyph atlas.
- Keeps focus, scroll offsets, popups, screens, selection, control state,
  hit tests, semantic trees, snapshots and the per-node geometry cache.

## Layout

| Module | Responsibility |
|---|---|
| `src/canvas.rs`, `src/canvas_state.rs`, `src/systems/canvas_sync.rs`, `src/systems/mount.rs` | `UICanvas`, `UICanvasMount`, render and scale modes, document and font assets; mounting canvases, canvases mounted at a host element |
| `src/mounted.rs`, `src/mounted/` | `MountedUiInstance`, `MountedNode`, `MountedDom`, `LiveNode`, `MountedPaint`, `PartStyles`, collections, selection, style storage; `title` hint popover (`src/mounted/tooltip.rs`) |
| `src/presentation.rs`, `src/presentation/` | typed reads and writes of one element's facets |
| `src/systems/style.rs`, `src/containers.rs`, `src/systems/layout.rs`, `src/systems/inline_layout.rs`, `src/systems/text.rs` | CSS load, restyle, style resolution, container settling; box layout, inline flow, shaping and glyph UVs |
| `src/systems/focus.rs`, `src/systems/scroll.rs`, `src/systems/controls.rs` | focus scopes, scroll offsets, `::-acacia-scrollbar*` part styles, native control behaviour, and the parts controls draw: `summary::marker` in the start padding the UA sheet gives a `summary`, `details::details-content` over the open body below the summary, a select's `::picker-icon` as its arrow, a `base-select` option's `::checkmark` in its start padding while selected, `::slider-track` and `::slider-fill` over a range input's or progress bar's box, and a range input's `::slider-thumb` at the value |
| `src/systems/hit_test.rs`, `src/systems/coordinates.rs`, `src/systems/geometry.rs` | window-to-canvas mapping, box hits, shared box geometry |
| `src/popup.rs`, `src/systems/popup.rs`, `src/screen_flow.rs` | `UiPopupLayer`, popup state and placement; `UiScreenStack` over the input context stack |
| `src/semantics.rs`, `src/systems/semantics.rs`, `src/systems/accessibility.rs`, `src/action_events.rs`, `src/audio_cue.rs` | `UiSemanticTree` and its platform publish; `UiActionSink`, `UiActionQueueExt`, audio cue dispatch |
| `src/packages.rs`, `src/extension.rs`, `src/extension/` | `UiPackageRegistry`, package elements and their extensions |
| `src/element_image.rs`, `src/geometry_cache.rs`, `src/systems/motion.rs`, `src/systems/surface.rs` | render and runtime textures shown as element images; `GeometryCache`, `NodeGeometry`, `BackgroundLayerGeometry`; frame requests while moving, layout for a frame drawn without an update |
| `src/snapshot.rs`, `src/snapshot/`, `src/inspection.rs` | `capture` and `restore` of presentation state; live tree, layout and computed style inspection |

## Key types

- `MountedUiInstance`: one canvas's computed styles, `PartStyles` (no taffy
  nodes), dirty flags, layout nodes, control state, runtime text, overrides,
  and per-view selection anchors (`selection_anchor`, `set_selection_anchor`).
- `LiveNode` / `MountedPaint`: capability handle for reading or mutating
  one live slot (`live_nodes`, `live_node`, `live_node_mut`), and the paint
  borrow split (`paint_view`) pairing read-only views with `&mut GeometryCache`.
- `UiDocumentStore`, `UICanvas` / `UICanvasMount` (`UiCanvasMountRefusal`),
  `UiPackageRegistry`, `UiPopupLayer`, `UiScreenStack`, `UiSemanticTree`.

## Flow

1. `LateUpdate`, before style: `ui_canvas_sync_system` mounts canvases,
   then extensions, script commands, popup state, prompts and CSS loads
   run against the settled mount.
2. `ui_style_resolution_system` resolves styles; after it, fonts,
   `ui_layout_system`, `ui_text_shaping_system`, `ui_popup_placement_system`.
3. After cursor sync: semantics, the accessibility publish, audio cues
   and `ui_motion_frame_system`.
4. `PreRender`: `ui_surface_layout_system` and `ui_element_image_system`
   run before `acacia-ui-draw` paints.

## Invariants and decisions

1. A `CompiledUiDocument` is shared and never written; the
   `MountedUiInstance` is the only half anything mutates, so two
   canvases mounting one document hover, scroll and restyle apart.
2. The presentation surface never changes topology: an element the
   author did not write cannot be reached, created or deleted, and
   every refusal comes from the closed `UiCommandError` set.
3. A document needing a package, schema version or extension the runtime
   lacks is refused whole (`UiPackageRefusal`). A package gets `UiElementId`
   handles once, at mount, and a handle from an earlier mount is refused.
4. A popup is a projection: the layer holds node indices; the subgraph is
   never copied or reparented, and its elements keep their identities.
5. Focus is one element per window; a `modal` scope keeps focus inside it,
   and how focus arrived (`UiFocusModality`) is kept apart from where it is.
6. Every scroll offset comes from `src/systems/scroll.rs` and stays
   within the box's content extent minus its viewport. A virtual list's
   block extent is the reach of all its rows plus its block-end inset,
   never the rows laid out, so its clamp and the scroll area agree.
7. The pointer and the presentation surface share one hit test: a box
   is hit where it is drawn, inside every clip above it.
8. Container queries settle by repeated layout passes; a document whose
   rules never settle is reported, not cut off by an iteration cap.
9. The semantic tree is derived from the document and mounted state,
   with the same `display` and `visibility` gate as paint and hit tests.
10. Paint never samples an element's render texture directly: it is
    copied once a frame before paint and paint reads the copy.
11. A non-empty `title` gives its element one internal `popover="hint"`
    node under the document root, made by the instance, not the
    presentation surface. Styled as the element's `::-acacia-tooltip`, it
    inherits from and is anchored to the element, no selector counts it
    among the root's children, and it raises no `toggle`.
12. A part is resolved into `PartStyles` and drawn by the code that owns
    its element, never laid out, so neither a `summary::marker` nor a
    `details::details-content` moves a box.
13. A select written with a leading `button` shows that button and draws
    no label of its own; the button is no control, and a `selectedcontent`
    in it is rewritten with the selected labels on every selection change.
14. An immediate write over an immediate override of the same longhand
    goes into the stored declaration, and a motion sample of a position
    reaches it as a canonical value, so a layer list moved every frame
    allocates nothing after its first write.
15. `stylesheets` is the cascade in tree order: the inline runs split at
    each stylesheet link, each link's sheet at its place, where a reload
    replaces it; a loaded sheet no link places follows them all.
16. Node and DOM storage are private to `mounted`; callers walk live slots
    through `LiveNode` and mutate through `LiveNode` or `UiElementId`.
    `set_parent` is the sole writer of `DomNode::parent` and asserts
    `parent < child`; tooltip hints assert `owner < hint`.

## Dependencies

- `acacia-ui-api` (with `ecs`), `acacia-ui-core`, `acacia-ui-style`,
  `acacia-ui-layout`, `acacia-ui-text`, `acacia-ui-controls`,
  `acacia-ui-paint`; `acacia-app`, `acacia-ecs`, `acacia-events`,
  `acacia-window`, `acacia-node`, `acacia-loader`, `acacia-binary`,
  `acacia-gpu`, `acacia-rhi`, `acacia-api-desc`, `acacia-core`,
  `acacia-curve`, `acacia-value`; `taffy`, `glam`, `postcard`, `serde`,
  `tracing`, `uuid`.
- `dependency_contract` (`runtime_facing_crates_exclude_the_editor`) keeps
  out `acacia-editor`, `acacia-editor-host` and `acacia-editor-app`.
- Dependents: `acacia-ui`, `acacia-ui-draw`, `acacia-ui-input`,
  `acacia-ui-script`, `acacia-ui-ffi`, `acacia-ui-editor`, `acacia-runtime`,
  `acacia-tween`, `acacia-vfx`, `acacia-video`, `acacia-graph-view-ui`,
  `acacia-editor-host`, `acacia-editor-app` and several editor crates.

## Features

- `authoring`: turns on `authoring` in `acacia-api-desc`, `acacia-binary`
  and `acacia-node`; turned on by `acacia-ui`'s `authoring`.
- `test-support`: exposes `test_support` (compile helpers, value builders,
  work counters) with `acacia-ui-compiler`, `acacia-ui-style/test-support`;
  turned on by the `test-support` features of `acacia-ui`, `acacia-ui-draw`
  and `acacia-ui-input`, and by dev-dependencies of UI and editor crates.

## Testing

- `src/tests/systems/`: one file per pass or concern (focus, scrolling,
  wheel chaining, scrollbars, popups, container and media queries, inline
  flow, pointer, semantics, screen flow and more); beside it `mounted/`,
  `presentation/`, `popup/`, `snapshot/`, `extension/` and `packages/`.
- `src/tests/systems/controls/`: control values and ranges, with
  `radio_groups.rs` for which radios a press answers for and
  `field_lines.rs` for where a text field puts its lines, caret and hits.
- Steps: `breadth.acacia-ui-mount`; `viewport.canvas-pointer-mapping` for
  `scaled_overlay_pointer_maps_viewport_position_to_canvas_layout`.

## Entry points

- The systems under Flow, scheduled by `crates/acacia-ui/src/plugin.rs`,
  which also calls `register_canvas_components`.
- `snapshot::capture` and `snapshot::restore`, called from
  `crates/acacia-ui-editor/src/play.rs` and
  `crates/acacia-ui-editor/src/world_view/world_loading.rs`.
