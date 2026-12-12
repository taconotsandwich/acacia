# acacia-ui-mount

The mounted half of a UI document: what one canvas makes of a shared
compiled document, and the per-frame passes that style it, lay it out,
place its popups and answer where the pointer lands.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Declares `UICanvas` and `TextRenderer`, mounting each compiled document
  as a `MountedUiInstance` in `UiDocumentStore`.
- Resolves styles against window themes (applying CSS Display 3 §2.7
  blockification and restyling children across flex/grid/`contents`
  transitions), settles container queries, lays out boxes through `taffy`
  (never establishing an inline formatting context on flex/grid
  containers), shapes text and fills the glyph atlas.
- Keeps focus, scroll offsets, popups, screens, selection, control state,
  hit tests, semantic trees, snapshots and the per-node geometry cache.

## Layout

| Module | Responsibility |
|---|---|
| `src/canvas.rs`, `src/canvas_state.rs`, `src/systems/canvas_sync.rs`, `src/systems/mount.rs` | `UICanvas`, `UICanvasMount`, render and scale modes, document and font assets; mounting canvases, canvases mounted at a host element |
| `src/mounted.rs`, `src/mounted/` | `MountedUiInstance`, `MountedNode`, `MountedDom`, `LiveNode`, `MountedPaint`, `PooledCopy`, liveness bitset, `PartStyles`, collections, selection; `title` hint popover (`tooltip.rs`) and default `<summary>` (`default_summary.rs`) |
| `src/presentation.rs`, `src/presentation/` | typed control, class, state, binding and collection presentation functions |
| `src/systems/layout/table_boxes.rs`, `src/systems/layout/tables.rs` | HTML tables: each table part's `TableBox` (with `colspan`, `rowspan` and `span`) marked on its layout node for CSS 2.1 table layout; collection-backed tables keep their own column projection |
| `src/systems/style.rs`, `src/containers.rs`, `src/systems/layout.rs`, `src/systems/layout/replaced.rs`, `src/systems/inline_layout.rs`, `src/systems/inline_layout/wrapping.rs`, `src/systems/text.rs` | CSS load, restyle, style resolution, container settling; box layout, replaced-element intrinsic sizing (`img`, `video`, `svg`, `canvas` 300×150 default) and atomic-inline classification, inline flow with CSS Text 3 common-ancestor `white-space` wrapping across text and atomic inline boxes, shaping and glyph UVs |
| `src/systems/focus.rs`, `src/systems/scroll.rs`, `src/systems/scroll/snap.rs`, `src/systems/scroll/into_view.rs`, `src/systems/controls.rs`, `src/systems/controls/parts.rs` | focus scopes, scroll offsets, CSS Scroll Snap 1 (`scroll-snap-stop: always` directional barriers, `scroll-padding` snapports, `scroll-margin` snap areas in snapping and `scroll_into_view`), `::-acacia-scrollbar*` part styles, native control behaviour (`nearest_activatable_ancestor` for button/`command`/`commandfor` activation), and the parts controls draw: `summary::marker` in the start padding the UA sheet gives a `summary`, `details::details-content` over the open body below the summary, a select's `::picker-icon` as its arrow, `::checkmark` on `base-select`/`base` options and checkbox/radio controls (`:checked` and `:indeterminate`), and laid-out `ControlPartBox` geometry for range input (`::slider-track`, `::slider-fill`, `::slider-thumb`) and `<progress>` (`::slider-track`, `::slider-fill`, indeterminate when `value` is absent or invalid) |
| `src/systems/hit_test.rs`, `src/systems/coordinates.rs`, `src/systems/geometry.rs` | window-to-canvas mapping, box and generated `::before`/`::after` hits (attributed to owner), shared box and OOF-hoisted generated-box geometry, Appendix E stacking (`BoxKey`, `StackingChildContent`) |
| `src/popup.rs`, `src/systems/popup.rs`, `src/screen_flow.rs` | `UiPopupLayer`, popup state and placement; `UiScreenStack` over the input context stack |
| `src/semantics.rs`, `src/systems/semantics.rs`, `src/systems/accessibility.rs`, `src/systems/accessibility/text.rs`, `src/action_events.rs`, `src/audio_cue.rs` | `UiSemanticTree` and its platform publish (opaque node ids, field text runs and text selection, table sizes, row indices and cell slots and spans from collection tables and laid-out HTML tables, a table named by its caption); `UiActionSink`, `UiActionQueueExt`, audio cue dispatch |
| `src/packages.rs`, `src/extension.rs`, `src/extension/` | `UiPackageRegistry`, package elements and their extensions |
| `src/element_image.rs`, `src/geometry_cache.rs`, `src/systems/motion.rs`, `src/systems/surface.rs` | render and runtime textures shown as element images; `GeometryCache`, `NodeGeometry`, `ControlPartGeometry`, `BackgroundLayerGeometry`; frame requests while moving, layout for a frame drawn without an update |
| `src/snapshot.rs`, `src/snapshot/`, `src/inspection.rs` | `capture` and `restore` of presentation state; live tree, layout and computed style inspection |

## Key types

- `MountedUiInstance`: one canvas's computed styles, `PartStyles` (no taffy
  nodes), dirty flags, layout nodes, control state, runtime text, authored
  binding values and inline custom-property copies, and per-view selection
  anchors (`selection_anchor`, `set_selection_anchor`).
- `LiveNode` / `MountedPaint` / `PooledCopy`: live-slot handle, paint borrow
  split (`paint_view`), and opaque parked template copy.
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
   Unanchored `<dialog>` elements keep CSS top-layer positioning (`inset`,
   `margin: auto`) instead of anchor placement; modal `<dialog>` elements
   project a viewport `::backdrop` hit target behind the dialog that
   targets the dialog element (`hit_test::on_popup_box` separates the
   dialog box from its backdrop).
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
   Each published `UiElementId` (slot plus generation) maps to an opaque
   `WindowAccessibilityNodeId` on `UiDocumentStore`, retired when its
   generation retires so stale ids never reach reused slots.
10. Paint never samples an element's render texture directly: it is
    copied once a frame before paint and paint reads the copy.
11. A non-empty `title` gives its element one internal `popover="hint"`
    node under the document root, made by the instance, not the
    presentation surface. Styled as the element's `::-acacia-tooltip`, it
    inherits from and is anchored to the element, no selector counts it
    among the root's children, and it raises no `toggle`.
12. A part is resolved into `PartStyles` and drawn by the code that owns
    its element, never laid out, so neither a `summary::marker` nor a
    `details::details-content` moves a box. `<details>` uses its first
    direct `<summary>` (or a synthesized `"Details"` summary excluded from
    selector child counts) laid out first via `VisualOrder`, enforces
    `name` accordion exclusivity, and queues `toggle` events flushed on
    disclosure invoke and popup reconciliation.
13. A select reads its live `<option>` and `<optgroup>` children (authored
    or collection-projected), reconciling selection and fallback when
    options change. A select written with a leading `button` shows that
    button and draws no label of its own; the button is no control, and a
    `selectedcontent` in it is rewritten with the selected labels on every
    selection or option-label change.
14. CSS transitions and `@keyframes` are the sole runtime writers of
    computed style values through `MountUiPropertyBackend`, applying
    sampled CSS values and compositor opacity without a separate
    imperative style override lane.
15. `stylesheets` is the cascade in tree order: the inline runs split at
    each stylesheet link, each link's sheet at its place, where a reload
    replaces it; a loaded sheet no link places follows them all.
16. Node and DOM storage are private to `mounted`; a liveness bitset bounds
    `LiveNode` walks to attached slots. `set_parent` asserts `parent < child`;
    tooltips assert `owner < hint`. Bound inline custom properties copy
    `inline_style` on first write, mark `STYLE_DIRTY` (walking custom-property
    and `[style]` readers), rebuild `style` lazily, and use variable virtual
    row sizing when a row root's size reads one. Released collection copies
    rebind within one reconcile (fresh generation, `styled = false`, inline
    copy dropped) or park in `PooledCopy` (detached, derived state and inline
    copy dropped, layout handles stamped by scaffold epoch). A generation
    high-water mark keeps adopted ids unique across reloads.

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

- `src/tests/systems/`: one file per pass or concern (`bind_style.rs`,
  `pooled_copies.rs`, `controls/`); beside it `mounted/`, `presentation/`,
  `popup/`, `snapshot/`, `extension/` and `packages/`.
- Steps: `breadth.acacia-ui-mount`; `viewport.canvas-pointer-mapping` for
  `scaled_overlay_pointer_maps_viewport_position_to_canvas_layout`.

## Entry points

- Systems under Flow, scheduled by `crates/acacia-ui/src/plugin.rs`
  (with `register_canvas_components`), plus `snapshot::capture`/`restore`
  from `acacia-ui-editor`.
