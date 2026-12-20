# acacia-ui-mount

The mounted half of a UI document: what one canvas makes of a shared
compiled document, and the per-frame passes that style it, lay it out,
place its popups and answer where the pointer lands.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Declares `UICanvas` and `TextRenderer`, mounting each compiled document
  as a `MountedUIInstance` in `UIDocumentStore`.
- Resolves styles against window themes (CSS Display 3 §2.7
  blockification), settles container queries, lays out boxes through
  `taffy`, shapes text and fills the glyph atlas.
- Keeps focus, scroll offsets, popups, screens, selection, control state,
  hit tests, semantic trees, snapshots and the per-node geometry cache.

## Layout

| Module | Responsibility |
|---|---|
| `src/canvas.rs`, `src/canvas_state.rs`, `src/text_renderer.rs`, `src/systems/canvas_sync.rs`, `src/systems/mount.rs`, `src/mounted.rs`, `src/mounted/` (`mounted/resolve_urls.rs`: at mount a relative `url()` resolves against the file that holds it, an `img`, `video` or `source` `src` or `poster` against the page, through `resolve_css_href`), `src/presentation.rs`, `src/presentation/` | `UICanvas`, `UICanvasMount`, `TextRenderer`, render/scale modes, document/font assets; canvas mounting and host-element mounts; `MountedUIInstance`, `MountedNode` (its runtime `values` shadow the document's attributes and its `removed` names hide the ones the document wrote, both read through `MountedDom::value` and kept by snapshots), `MountedDom`, `LiveNode`, `MountedPaint`, `PooledCopy`, liveness bitset, `PartStyles`, collections, selection; `title` hint popover (`tooltip.rs`), default `<summary>` (`default_summary.rs`) and the nodes of an input's picker popup (`picker.rs`); typed control, class, state, binding and collection presentation functions; the custom command an invocation stands for, its id hashing the command with its `--`; an input's value as a number (`value_number.rs`, HTML `valueAsNumber`, absent where HTML reads NaN) |
| `src/systems/layout/table_boxes.rs`, `src/systems/layout/tables.rs`, `src/systems/layout/anonymous_tables.rs`, `src/systems/style.rs`, `src/containers.rs`, `src/systems/layout.rs`, `src/systems/layout/anchors.rs`, `src/systems/layout/replaced.rs`, `src/systems/inline_layout.rs`, `src/systems/inline_layout/wrapping.rs`, `src/systems/inline_layout/pieces.rs`, `src/systems/inline_layout/bidi.rs`, `src/systems/inline_layout/reorder.rs`, `src/systems/inline_layout/whitespace.rs`, `src/systems/text.rs`, `src/systems/prompt.rs` | HTML tables: each table part's `TableBox` (with `colspan`, `rowspan` and `span`) marked on its layout node for CSS 2.1 table layout, an anonymous table around table parts no table holds (§17.2.1), and every cell repainted when a collapsed border it may paint changes; collection-backed tables keep their own column projection; CSS load, restyle, style resolution, container settling; `anchor()` in the insets of an out-of-flow box the popup layer does not place (CSS Anchor Positioning 1 §3.2), measured against the layout of each pass, open popups placed first, and handed to layout until no measure changes: of the elements laid out strictly before the box (§2.3: the same containing block, the initial one shared with fixed boxes, and a lower top layer or an earlier place, else the same of a block up the anchor's chain), a name picks the last match in tree order, and no name the one `position-anchor` names, or for `auto` the one the popup layer anchors the box to; a measure stands until the next layout, whatever scrolls; box layout, replaced-element intrinsic sizing (`img`, `video`, `svg`, `canvas` 300×150 default) and atomic-inline classification, a text `<input>`'s `size`-character (default 20) and `<textarea>`'s `cols`×`rows` (default 20×2) intrinsic size, a `<select>`'s option-driven intrinsic size with `::picker-icon` room, and a block `<button>`'s vertically centred content (a column flex box around its content), inline flow with CSS Text 3 common-ancestor `white-space` wrapping across text and atomic inline boxes, text shaped as one run across inline-box edges unless the edge's margin, border or padding or a change of font, font size or letter spacing breaks it (CSS Text 3 §7.3), bidi levels resolved once over a context's whole paragraph (UAX #9) of its text in source order, U+FFFC for each atomic inline, a paragraph separator for each forced break and each inline box's `unicode-bidi` controls (CSS Writing Modes 3 §2.4.2), opened again after a separator, each piece shaped at the levels its text resolved to and never on its own, lines broken in source order with each box's start and end edges measured where it opens and closes, then put in visual order (L1, L2) with each box's start edge on the stretch it starts at on its first line and its end edge on the one it ends at on its last (§2.4.3), so a line measures as wide as it lays out, and a box as wide as a measure found its lines, to a sixty-fourth of a pixel, breaks them where that measure did (`inline_layout/cache.rs` `break_width`); text with nothing right to left in boxes that all run left to right skips both, and Arabic does not join across a cut, an element's `::before`/`::after` laid out in its lines as an inline box of its own with its own edges, `vertical-align`, per-line fragments and colour (its glyphs marked with a range class in the element's shape, `inline_layout/lines.rs`), or as an atomic inline box when `display` is `inline-block`, `inline-flex`, `inline-grid` or `inline-table`, whitespace-only text that lays out only where its resolved `white-space` keeps it and never in flex, grid or table-part boxes, shaping and glyph UVs, input prompt sync (a `<kbd acacia-input-action>` shows its binding's name as text, or its glyph as one `<img>` child with the asset key as `src` and the name as `alt`, made on first use, rewritten in place and hidden when the binding has no glyph; `mounted/prompt_image.rs`; a prompt inside a collection item shows the text only) |
| `src/systems/focus.rs`, `src/systems/scroll.rs`, `src/systems/scroll/snap.rs`, `src/systems/scroll/into_view.rs`, `src/systems/controls.rs`, `src/systems/controls/parts.rs`, `src/systems/hit_test.rs`, `src/systems/window_hit.rs`, `src/systems/inert.rs`, `src/systems/coordinates.rs`, `src/systems/geometry.rs` | focus scopes and what takes focus (controls, links: an `a` with an `href`), scroll offsets, CSS Scroll Snap 1 (`scroll-snap-stop: always` directional barriers, `scroll-padding` snapports, `scroll-margin` snap areas in snapping and `scroll_into_view`), `::-acacia-scrollbar*` part styles, native control behaviour (`nearest_activatable_ancestor` for button/`command`/`commandfor` activation; an `<input>` of type `hidden` is no control, and `button`/`submit`/`reset` are buttons showing `value` or their default label as their own run; `controls/form.rs`: a control's form owner (the `<form>` its `form` attribute names, else its nearest `<form>`), submit and reset buttons, implicit submission, and reset (a select back to its default selection); radios group by name and form owner; `controls/field_scroll.rs`: the scroll a focused field derives from its caret, across for one line and down to the caret's line too in a textarea), and the parts controls draw: `summary::marker` in the start padding the UA sheet gives a `summary`, `details::details-content` over the open body below the summary, a select's `::picker-icon` as its arrow, `::checkmark` on `base-select`/`base` options and checkbox/radio controls (`:checked` and `:indeterminate`), and laid-out `ControlPartBox` geometry for range input (`::slider-track`, `::slider-fill` up to the thumb's centre, `::slider-thumb` travelling inside the track's content box; the value on its `step`, 1 by default) and `<progress>` (`::slider-track`, `::slider-fill`, indeterminate when `value` is absent or invalid); `controls/color.rs`: `<input type=color>`, its value sanitized as it is written and serialized as HTML says for `alpha` and `colorspace` (again when either is written), its `::color-swatch` and its picker section; `controls/date_time.rs`, `date_field.rs`, `calendar.rs`: `<input type=date|month|week|time|datetime-local>`, values sanitized to HTML's valid strings and read as numbers, `min`/`max`/`step` with HTML's step bases, a face of segments in ISO order (the input's own run) the keyboard edits one at a time with the focused one filled and a calendar `::picker-icon`, and the picker's calendar, month grid and hour, minute and second grids, today from the std clock (none on wasm32-unknown); `controls/picker.rs`: the one internal `popover="auto"` per canvas an input picks its value in, made on first open under the root and pointed at each input that opens it, its box that input's `::-acacia-picker` (the last input kept for its styling while closed) and what it holds styled by the UA picker sheet alone, hidden from selector child counts, raising no `toggle`; a color picker's close commits (`change`), or on Escape puts back the value it opened with, and a date-like pick is committed as it is made; a form reset puts back a color or date-like input's written value; `controls/file.rs`: `<input type=file>`, the files chosen, its value `C:\fakepath\` and the first file's name with only the empty string writable, a face of what it holds after its button, the `::file-selector-button` laid out and painted as its `::before` box with the label as content (`systems/style.rs`), the extensions `accept` offers, and the window file dialog an activation asks for, one per canvas at a time; a form reset empties it; a tab panel no tab selects reads as `hidden` and an `acacia-split-view`'s two panes keep their share in their `style` attribute after the authored declarations (`write_engine_style`), so the engine-element sheet holds no rule for either; window-to-canvas mapping, which canvas of a window a point reaches (mounted canvases only where their host shows their element, scrollbars before content, nothing past a modal popup), box and generated `::before`/`::after` hits, inline generated boxes among them (attributed to owner), `inert` subtrees (HTML §6.3) that no hit, focus or semantics reach, shared box and OOF-hoisted generated-box geometry, Appendix E stacking (`BoxKey`, `StackingChildContent`) with a table's parts in the CSS 2.1 §17.5.1 layers, and a text field's own text and selection clipped to its content box (`field_clip_rect`) |
| `src/popup.rs`, `src/systems/popup.rs`, `src/screen_flow.rs`, `src/semantics.rs`, `src/systems/semantics.rs`, `src/systems/accessibility.rs`, `src/systems/accessibility/text.rs`, `src/action_events.rs`, `src/audio_cue.rs`, `src/packages.rs`, `src/extension.rs`, `src/extension/` | `UIPopupLayer`, popup state and placement (an open popup carries the `open` attribute and closing removes it, as a closed `<details>` does; an auto popover shown hides the open auto popovers that are not its ancestors; `commandfor` and `interestfor` name an id as written; `authored::pick_named_anchor` is the one `anchor-name` lookup, picking the last match in tree order for both popups and `anchor()`); `UIScreenStack` over the input context stack; `UISemanticTree` and its platform publish (opaque node ids, field text runs and text selection, table sizes, row indices and cell slots and spans from collection tables and laid-out HTML tables, a static table's `th` a column header, row header or cell by its `scope` or the data cells beside it, a table named by its caption); `UIActionSink`, `UIActionQueueExt`, queued code dispatch (`action_events/dispatch.rs`), audio cue dispatch from the targets events reached; `UIPackageRegistry`, package elements and their extensions |
| `src/element_image.rs`, `src/geometry_cache.rs`, `src/motion.rs`, `src/systems/motion.rs`, `src/systems/surface.rs`, `src/snapshot.rs`, `src/snapshot/`, `src/inspection.rs`, `src/script.rs` | render/runtime element images; `GeometryCache`, `NodeGeometry`, `ControlPartGeometry`, `BackgroundLayerGeometry`; `MountUIPropertyBackend`, motion frame requests, surface-only layout; Versioned `capture` and `restore` of presentation state; live tree, layout and computed style inspection; Explicit opt-in script API re-exports |

## Key types

- `UIActionSink`: capture, target and bubble; code dispatch freezes the path and queues raised events on the store's
  shared dispatch queue. An event that reaches its target notes it on its `MountedUIInstance`; `ui_audio_cue_system`
  resolves the notes against the settled styles, since the event can be the one that changes them (`:hover`).
- Listener slots: `MountedUIInstance::add_event_listener` puts a slot on its element that owns the
  `UIListenerCallback` and answers to a fresh `UIListenerId` (process-wide, never reused). Dropping the slot
  (removal, a `once` delivery, its node leaving the tree, document replacement, unmount, a store insert over the
  canvas, `retain`, the store dropping) releases the callback. `UIDocumentStore::remove_listeners_of` drops every
  slot one owner holds.
- `MountedUIInstance`: computed styles, `PartStyles` (no taffy nodes), dirty flags, layout, control, text and
  binding state, inline custom-property copies, hover chain, commit baselines, last click, selection anchors,
  cancelable events' `HeldDefault`s and where the latest published focus change left focus, so a pending focus
  restoration publishes once.

## Flow

1. `LateUpdate`: `ui_canvas_sync_system`, extensions, script commands, held
   defaults, popups, prompts and CSS loads; then `ui_style_resolution_system`,
   fonts, `ui_layout_system`, `ui_text_shaping_system`,
   `ui_popup_placement_system`, semantics, accessibility, audio cues and
   `ui_motion_frame_system`.
2. `PreRender`: `ui_surface_layout_system`, `ui_element_image_system`.

## Invariants and decisions

1. A `CompiledUIDocument` is shared and immutable; only `MountedUIInstance`
   mutates, so canvases mounting one document stay independent.
2. The presentation surface never alters topology; refusals come from the
   closed `UICommandError` set.
3. Missing packages, schema versions or extensions refuse mount whole
   (`UIPackageRefusal`). A canvas given another document mounts it afresh;
   `UIElementId` handles issue once per mount, earlier-mount ones refused.
4. Popups project node indices without copying or reparenting subgraphs.
   Unanchored `<dialog>` keeps CSS top-layer positioning; modal `<dialog>`
   adds a viewport `::backdrop`. A closed authored popup is hidden by the
   UA sheet's rules; the runtime's own hint and picker boxes by the style pass.
5. Focus is one element per window; a `modal` scope traps focus inside it,
   and `UIFocusModality` is kept apart from which element holds focus.
6. `src/systems/scroll.rs` owns all scroll offsets, clamped to content
   extent minus viewport; virtual-list extent spans all rows plus inset.
7. Input and presentation share one hit test: a box is hit where it is
   drawn, inside every clip above it, on the canvas `window_hit` names.
8. Container queries, then `anchor()` insets, settle by repeated layout passes;
   what never settles is reported, not cut off by an iteration cap.
9. Semantics share paint/hit-test `display` and `visibility` gating
   (`MountedDom::is_shown`). Each `UIElementId` maps to an opaque `WindowAccessibilityNodeId` on
   `UIDocumentStore`, retired with its generation. An `inert` subtree
   leaves the tree, as does all outside an open modal popup; a canvas a
   host modal scope or screen covers publishes nothing.
10. Paint never samples an element's render texture directly: it is copied
    once a frame before paint and paint reads the copy.
11. A non-empty `title` creates one internal `popover="hint"` under the
    root (`::-acacia-tooltip`), anchored to its owner, excluded from
    selector child counts and raising no `toggle`.
12. Parts resolve into `PartStyles` without layout nodes, moving no boxes.
    `<details>` orders its first direct `<summary>` (or a synthesized one
    hidden from selectors) first via `VisualOrder`, enforces `name`
    accordions and queues `toggle` events.
13. `<select>` reconciles selection against live `<option>`/`<optgroup>`
    children; a leading `<button>` replaces the default label and rewrites
    its `<selectedcontent>` on selection and label edits.
14. CSS transitions and `@keyframes` are the sole runtime style writers, via
    `MountUIPropertyBackend`. `stylesheets` keeps tree-order cascade:
    inline runs split at linked sheets; unlinked loaded sheets trail.
15. Node/DOM storage is private to `mounted`; a liveness bitset bounds
    `LiveNode` walks, and `set_parent`, tooltips and default summaries
    assert owner-before-child slot order. Bound inline custom properties
    copy `inline_style` on first write. Released copies rebind or park in
    `PooledCopy` (fresh generation, derived state dropped); a high-water
    mark keeps adopted ids unique.
16. Cascade and `MountedDom::line_height` measure `ch`, `ex`, `normal` in the
    instance's `FontMetricsSource`; a new snapshot restyles font-measuring
    elements only, a root font size or line height change `rem`/`rlh` ones.
    Line boxes, keyframe `lh` units and `<canvas>` draw-list text snap `normal`
    line-height metrics onto device pixels (`LineHeight::resolve_on_device_pixels`);
    a new scale relays out.
17. Interaction, select, text, `value`, `dir` and child edits notify the
    selector and automatic-direction readers they affect; only elements
    whose matches flip restyle. Cell span writes invalidate layout.
18. Code dispatch collects a node's listener slots on reaching the node and
    calls each only while its slot is still there, a `once` slot removed
    first, holding a clone of the callback and no store borrow. A listener
    may remove itself, its node or the document; one added to the node
    being dispatched waits for the next event.
19. A line height smaller than the content area leaves the leading
    negative, so an inline box's descent may be negative and its box lie
    wholly above the baseline; a line box is the span between its boxes'
    tops and bottoms, so a `line-height` of zero lays out as a line box of
    zero height, whatever the font size; `vertical-align: top` and `bottom`
    align to the line box's top and bottom edges, extending descent or ascent.

## Dependencies

- `acacia-ui-api` (`ecs`), `acacia-ui-core`, `acacia-ui-style`, `acacia-ui-layout`, `acacia-ui-text`,
  `acacia-ui-controls`, `acacia-ui-paint`, `acacia-app`, `acacia-ecs`, `acacia-events`, `acacia-window`,
  `acacia-node`, `acacia-loader`, `acacia-binary`, `acacia-gpu`, `acacia-rhi`, `acacia-api-desc`, `acacia-core`,
  `acacia-curve`, `acacia-value`; `taffy`, `glam`, `postcard`, `serde`, `tracing`, `uuid`, `unicode-bidi`.
- `dependency_contract` (`runtime_facing_crates_exclude_the_editor`) keeps out `acacia-editor`, `acacia-editor-host`
  and `acacia-editor-app`.
- Dependents: `acacia-ui`, `acacia-ui-draw`, `acacia-ui-input`, `acacia-ui-script`, `acacia-ui-ffi`,
  `acacia-ui-editor`, `acacia-runtime`, `acacia-tween`, `acacia-vfx`, `acacia-video`, `acacia-graph-view-ui`.

## Features

- `authoring`: `authoring` in `acacia-api-desc`, `acacia-binary`, `acacia-node`.
- `test-support`: `test_support`, `acacia-ui-compiler` and `acacia-ui-style/test-support`; for UI/editor dev-dependencies.

## Testing

- `src/tests/`: `systems/` (one file per pass, `controls/`), `mounted/`,
  `presentation/`, `popup/`, `snapshot/`, `extension/`, `packages/`;
  `action_stream/listeners.rs` covers listener slots and listeners that change the tree during dispatch.
- `src/tests/systems/layout_check.rs`: every page under `tests/layout-check` (`wpt/`: box-based Web Platform Tests passing at the commit in `wpt/COMMIT`, with `LICENSE.md` and `fonts/Ahem.ttf`; `fixtures/`: expected boxes worked out by hand) is mounted at 800 by 600 with Ahem; the `data-expected-*`, `data-offset-*` and `data-total-*` of what its `checkLayout(selector)` calls name are compared at one pixel with `layout_rect` and `layout_size`.
- Steps: `breadth.acacia-ui-mount`; `fast.ui-layout-check`; `viewport.canvas-pointer-mapping` (`scaled_overlay_pointer_maps_viewport_position_to_canvas_layout`).

## Entry points

- Systems under Flow, scheduled by `crates/acacia-ui/src/plugin.rs` (with `register_canvas_components`); `snapshot::{capture,restore}`.
- `script`: opt-in script surface re-exporting canvas, screen-stack and text-renderer types.
