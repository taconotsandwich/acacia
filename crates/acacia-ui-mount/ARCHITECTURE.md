# acacia-ui-mount

The mounted half of a UI document: what one canvas makes of a shared UI
`NodeAsset`, and the per-frame style, layout, popup, and hit-test passes.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Declares `UICanvas` (`Handle<NodeAsset>`), mounting each UI `NodeAsset`
  as a `MountedUIInstance` in `UIDocumentStore` with `NodeInstanceSource`
  on `<acacia-component>` expansions.
- Resolves styles against window themes (CSS Display 3 §2.7
  blockification), settles container queries, lays out boxes through
  `taffy`, shapes text and fills the glyph atlas.
- Keeps focus, scroll offsets, popups, selection, control state,
  hit tests, semantic trees, snapshots and the per-node geometry cache.

## Layout

| Module | Responsibility |
|---|---|
| `src/canvas.rs`, `src/integer_scale.rs`, `src/canvas_state.rs`, `src/components.rs`, `src/ecs_dom.rs`, `src/systems/bindings.rs`, `src/systems/canvas_sync.rs`, `src/systems/mount.rs`, `src/mounted.rs`, `src/mounted/` (`mounted/store.rs`: `UIDocumentStore`; `mounted/resolve_urls.rs`: at mount a relative `url()` resolves against the file that holds it, an `img`, `video` or `source` `src` or `poster` against the page, through `resolve_css_href`; `mounted/template_dom.rs` probes detached `<template>` ECS roots), `src/presentation.rs`, `src/presentation/` | `UICanvas` (`frame_mode`/`CanvasFrameMode` framing primary-window overlays inside `target_camera` or `UIFrameContext.main_window_camera`, `integer_scale`), `UICanvasMount`, `UIWorldPlacement` (the 2D or 3D node a world-space canvas stands at), render/scale modes, whole-number physical-pixel canvas scaling (`IntegerCanvasScale`, `1.0` pixel-glyph vs `atlas_scale` smooth-glyph scale), document/font assets; canvas mounting and host-element mounts; ECS components (`UIElement`, `UIText` clonable via `ComponentClone` with `#[entities]`; `UIGeneratedChild` marked `skip_entity` on generated tooltips, default summaries and prompt images; `UIComputedStyle`, `UIPartStyles`, `UILayoutState`, `UIControlState`, `UITextState` marked `skip`; `UICanvasBindings` and `UICanvasCollections` synced via `ui_binding_sync_system` and `ChangeReader`/`Changed<...>` through the element write API) parented under the canvas via `Parent`/`Children`; `UIWorldViews` / `UITreeView`, `MountedUIInstance`, collections (detached ECS `<template>` prototypes cloned via `World::clone_entity_recursive`), selection; `title` hint popover (`tooltip.rs`), default `<summary>` (`default_summary.rs`) and picker popup (`picker.rs`); typed control, class, state, binding and collection presentation functions; the placement of every node in one walk (`presentation_placements`) and the mark that says none moved (`presentation_placement_mark`); custom command id hashing; HTML `valueAsNumber` (`value_number.rs`); a text field's selection and ranges in UTF-8 bytes, and in the UTF-16 units C# counts (`text_utf16.rs`) |
| `src/systems/layout/table_boxes.rs`, `src/systems/layout/tables.rs`, `src/systems/layout/anonymous_tables.rs`, `src/systems/style.rs`, `src/containers.rs`, `src/systems/layout.rs`, `src/systems/layout/anchors.rs`, `src/systems/layout/replaced.rs`, `src/systems/inline_layout.rs`, `src/systems/inline_layout/wrapping.rs`, `src/systems/inline_layout/pieces.rs`, `src/systems/inline_layout/bidi.rs`, `src/systems/inline_layout/reorder.rs`, `src/systems/inline_layout/whitespace.rs`, `src/systems/text.rs` | HTML tables: each table part's `TableBox` (with `colspan`, `rowspan` and `span`) marked on its layout node for CSS 2.1 table layout, an anonymous table around table parts no table holds (§17.2.1), and every cell repainted when a collapsed border it may paint changes; collection-backed tables keep their own column projection; CSS load, restyle, style resolution, container settling; `anchor()` and `anchor-size()` in out-of-flow boxes the popup layer does not place (CSS Anchor Positioning 1 §§ 3.2, 3.3), measured against the layout of each pass, open popups placed first, and handed to layout until no measure changes: of the elements laid out strictly before the box (§2.3: the same containing block, the initial one shared with fixed boxes, and a lower top layer or an earlier place, else the same of a block up the anchor's chain), a name picks the last match in tree order, and no name the one `position-anchor` names, or for `auto` the one the popup layer anchors the box to; a measure stands until the next layout, whatever scrolls; box layout, replaced-element intrinsic sizing (`img`, `video`, `svg`, `canvas` 300×150 default) and atomic-inline classification, a text `<input>`'s `size`-character (default 20) and `<textarea>`'s `cols`×`rows` (default 20×2) intrinsic size, a `<select>`'s option-driven intrinsic size with `::picker-icon` room, and a block `<button>`'s vertically centred content (a column flex box around its content), inline flow with CSS Text 3 common-ancestor `white-space` wrapping across text and atomic inline boxes, text shaped as one run across inline-box edges unless the edge's margin, border or padding or a change of font, font size or letter spacing breaks it (CSS Text 3 §7.3), bidi levels resolved once over a context's whole paragraph (UAX #9) of its text in source order, U+FFFC for each atomic inline, a paragraph separator for each forced break and each inline box's `unicode-bidi` controls (CSS Writing Modes 3 §2.4.2), opened again after a separator, each piece shaped at the levels its text resolved to and never on its own, lines broken in source order with each box's start and end edges measured where it opens and closes, then put in visual order (L1, L2) with each box's start edge on the stretch it starts at on its first line and its end edge on the one it ends at on its last (§2.4.3), so a line measures as wide as it lays out, and a box as wide as a measure found its lines, to a sixty-fourth of a pixel, breaks them where that measure did (`inline_layout/cache.rs` `break_width`); text with nothing right to left in boxes that all run left to right skips both, and Arabic does not join across a cut, an element's `::before`/`::after` laid out in its lines as an inline box of its own with its own edges, `vertical-align`, per-line fragments and colour (its glyphs marked with a range class in the element's shape, `inline_layout/lines.rs`), or as an atomic inline box when `display` is `inline-block`, `inline-flex`, `inline-grid` or `inline-table`, whitespace-only text that lays out only where its resolved `white-space` keeps it and never in flex, grid or table-part boxes, shaping and glyph UVs, every document's text placed again in the atlas when its `placement_revision` changes (`refresh_document_glyph_uvs`), since placed text asks the atlas for nothing and an emptied atlas holds none of it; prompt glyph image management (`mounted/prompt_image.rs`, driven by `acacia-ui-input`) |
| `src/systems/focus.rs`, `src/systems/scroll.rs`, `src/systems/scroll/snap.rs`, `src/systems/scroll/into_view.rs`, `src/systems/controls.rs`, `src/systems/controls/parts.rs`, `src/systems/hit_test.rs`, `src/systems/window_hit.rs`, `src/systems/inert.rs`, `src/systems/coordinates.rs`, `src/systems/geometry.rs` | focus scopes and what takes focus (controls, links: an `a` with an `href`), scroll offsets, CSS Scroll Snap 1 (`scroll-snap-stop: always` directional barriers, `scroll-padding` snapports, `scroll-margin` snap areas in snapping and `scroll_into_view`), standard scrollbar geometry and painting (`scrollbar-width`, `scrollbar-color`, `scrollbar-gutter`), native control behaviour (`nearest_activatable_ancestor` for button/`command`/`commandfor` activation; an `<input>` of type `hidden` is no control, and `button`/`submit`/`reset` are buttons showing `value` or their default label as their own run; `controls/form.rs`: a control's form owner (the `<form>` its `form` attribute names, else its nearest `<form>`), submit and reset buttons, implicit submission, and reset (a select back to its default selection); radios group by name and form owner; `controls/field_scroll.rs`: the scroll a focused field derives from its caret, across for one line and down to the caret's line too in a textarea), and the parts controls draw: `summary::marker` in the start padding the UA sheet gives a `summary`, `details::details-content` over the open body below the summary, a select's `::picker-icon` as its arrow, `::checkmark` on `base-select` options, and built-in `ControlPartBox` geometry for `auto` range input (a 4 px groove, unless the input is no higher and its own background is the groove, its fill and a round 12 px thumb), checkbox/radio, and `<progress>` (indeterminate when `value` is absent or invalid); `controls/color.rs`: `<input type=color>`, its value sanitized as it is written and serialized as HTML says for `alpha` and `colorspace` (again when either is written), its built-in swatch and its picker section; `controls/date_time.rs`, `date_field.rs`, `calendar.rs`: `<input type=date|month|week|time|datetime-local>`, values sanitized to HTML's valid strings and read as numbers, `min`/`max`/`step` with HTML's step bases, a face of segments in ISO order (the input's own run) the keyboard edits one at a time with the focused one filled and a calendar `::picker-icon`, and the picker's calendar, month grid and hour, minute and second grids, today from the std clock (none on wasm32-unknown); `controls/picker.rs`: the one internal `popover="auto"` per canvas an input picks its value in, made on first open under the root and pointed at each input that opens it, its box and what it holds styled by the UA picker sheets alone, hidden from selector child counts, raising no `toggle`; a color picker's close commits (`change`), or on Escape puts back the value it opened with, and a date-like pick is committed as it is made; a form reset puts back a color or date-like input's written value; `controls/file.rs`: `<input type=file>`, the files chosen, its value `C:\fakepath\` and the first file's name with only the empty string writable, a face of what it holds after its button, the `::file-selector-button` laid out and painted as its `::before` box with the label as content (`systems/style.rs`), the extensions `accept` offers, and the window file dialog an activation asks for, one per canvas at a time; a form reset empties it; a tab panel no tab selects reads as `hidden` and an `acacia-split-view`'s two panes keep their share in their `style` attribute after the authored declarations (`write_engine_style`), so the engine-element sheet holds no rule for either; window-to-canvas mapping, which canvas of a window a point reaches (mounted canvases only where their host shows their element, scrollbars before content, nothing past a modal popup), box and generated `::before`/`::after` hits, inline generated boxes among them (attributed to owner), `inert` subtrees (HTML §6.3) that no hit, focus or semantics reach, shared box and OOF-hoisted generated-box geometry, Appendix E stacking (`BoxKey`, `StackingChildContent`) with a table's parts in the CSS 2.1 §17.5.1 layers, and a text field's own text and selection clipped to its content box (`field_clip_rect`) |
| `src/popup.rs`, `src/systems/popup.rs`, `src/semantics.rs`, `src/systems/semantics.rs`, `src/systems/accessibility.rs`, `src/systems/accessibility/text.rs`, `src/action_events.rs`, `src/packages.rs`, `src/extension.rs`, `src/extension/` | `UIPopupLayer`, popup state and placement (an open popup carries the `open` attribute and closing removes it, as a closed `<details>` does; an auto popover shown hides the open auto popovers that are not its ancestors; `commandfor` and `interestfor` name an id as written; `authored::pick_named_anchor` is the one `anchor-name` lookup, picking the last match in tree order for both popups and `anchor()`); `UISemanticTree` and its platform publish (opaque node ids, field text runs and text selection, table sizes, row indices and cell slots and spans from collection tables and laid-out HTML tables, a static table's `th` a column header, row header or cell by its `scope` or the data cells beside it, a table named by its caption); `UIActionSink`, `UIActionQueueExt`, queued code dispatch (`action_events/dispatch.rs`); `UIPackageRegistry`, package elements and their extensions |
| `src/element_image.rs`, `src/geometry_cache.rs`, `src/motion.rs`, `src/systems/motion.rs`, `src/systems/surface.rs`, `src/text_edit_queue.rs`, `src/snapshot.rs`, `src/snapshot/`, `src/inspection.rs`, `src/dom/`, `src/engine.rs`, `src/script.rs`, `src/media_preferences.rs` | element images (`UIImage`, `set_element_image`, `set_element_rgba8_image` sharing `UIElementImages` so the last write wins and equal RGBA8 pixels keep their upload revision; `UIImageParts` spells one for the C ABI and the editor session); `GeometryCache`, `NodeGeometry`, `ControlPartGeometry`, `BackgroundLayerGeometry`; `MountUIPropertyBackend`, motion frame requests, surface-only layout; `UITextEditQueue` / `UITextEditCommand` for native-menu text edits; versioned `capture` and `restore` of presentation state; live tree, layout and computed style inspection; thin ECS DOM API (`Document`, `Element`, `DomTokenList`, `CssStyleDeclaration`, `UICollectionRows`, style/attribute ops) and `engine` entry helpers (`UICanvasDocumentHandle`, `document_from_world`, `document_deferred`; a write answers only that it was accepted or why it was refused, and a deferred document answers the errors `presentation/check.rs` and `UIDeclarations` find at the call, and `dom/refused.rs` logs the ones a queued write meets when it runs); explicit opt-in script API re-exports; `UIMediaPreferences`, the media facts every canvas's style reads, its text scale and reduced motion each the value a script set, else the reader's system setting where `PlayerSettings` follows it, else the project's default, which `ui_media_preferences_system` reads from `SystemPreferences` and `PlayerSettings` each frame; a changed text scale restyles every node |

## Key types

- `UIActionSink`: emits one target `EngineEventQueue` record per dispatched DOM event; when a code listener
  hears the event, queues it on the store's shared dispatch queue for `acacia-events::dispatch_on_parent_chain`.
- Listener slots: `MountedUIInstance::add_event_listener` stores slots in `acacia-events::EventListeners`
  on the ECS `World`, keyed by element entity and DOM event name under a monotonic `UIListenerId`. Despawning
  an element entity (unmount, document replacement, collection reconcile) drops its listeners via
  `install_entity_listener_cleanup`; `UIDocumentStore::remove_listeners_of` drops every slot one owner holds.
- `MountedUIInstance`: canvas/root entities, `LayoutTree`, `VisualOrder`, `PaintList`, `GeometryCache`,
  popups, bindings, collections, hover chain, commit baselines, last click, selection anchors,
  cancelable events' `HeldDefault`s and latest published focus arrival. Per-element and per-text state lives
  on ECS entities (`UIElement`, `UIText`, `UIComputedStyle`, `UIPartStyles`, `UILayoutState`, `UIControlState`,
  `UITextState`) linked by `Parent`/`Children`. `measure_cache` keeps, for each entity a layout pass
  measured or shaped, only the shapes that pass used: text whose value keeps changing holds no shape per value. Each `UILayoutState` moves its canvas's `UIMarkCounts` with its own marks, so `any_dirty` walks only when a mark is counted; `UIComputedStyle` and `UILayoutState` count there each write that can restack.

## Flow

1. `LateUpdate`: `ui_canvas_sync_system`, extensions, `ui_binding_sync_system`,
   held defaults, popups and CSS loads; then `ui_style_resolution_system`, fonts,
   `ui_layout_system` (invoking `UIPromptSync` when virtualized rows materialize),
   `ui_text_shaping_system`, `ui_popup_placement_system`, semantics, accessibility and `ui_motion_frame_system`.
2. `PreRender`: `ui_surface_layout_system`, `ui_element_image_system`.

## Invariants and decisions

1. A UI `NodeAsset` (`UINodeDocument`) is shared and immutable; only `MountedUIInstance`
   mutates, so canvases mounting one document stay independent.
2. No DOM call creates, moves, clones or removes an element: a script changes
   what a document shows through bindings and collections. DOM refusals come
   from the closed `UICommandError` set.
3. Missing packages, schema versions or extensions refuse mount whole
   (`UIPackageRefusal`). A canvas given another document mounts it afresh;
   each mount spawns fresh ECS entities, so earlier-mount handles are refused.
4. Popups project element entities without copying or reparenting subgraphs.
   Unanchored `<dialog>` keeps CSS top-layer positioning; modal `<dialog>`
   adds a viewport `::backdrop`. A closed authored popup is hidden by the
   UA sheet's rules; the runtime's own hint and picker boxes by the `hidden` attribute.
5. A window has one focus. A `modal` scope traps it, then gives it back to the
   canvas it took it from; `UIFocusModality` is apart from what holds it.
6. `src/systems/scroll.rs` owns all scroll offsets, clamped to content
   extent minus viewport; virtual-list extent spans all rows plus inset.
   Scroll glide, fling, and smooth scroll motion run through `UIMotionPort`.
7. Input and presentation share one hit test: a box is hit where it is
   drawn, inside every clip above it, on the canvas `window_hit` names.
   `window_hit/landing.rs` keeps landings while no element has a mark or compositor opacity, and the stacking plan and
   scrolling boxes through marks that cannot restack: until a longhand in `geometry/reads.rs`, a scroll or a box moves.
8. Container queries, then `anchor()` insets, settle by repeated layout passes;
   what never settles is reported, not cut off by an iteration cap.
9. Semantics share paint/hit-test `display` and `visibility` gating
   (`UITreeView::is_shown`). Each element `Entity` maps to an opaque
   `WindowAccessibilityNodeId` on `UIDocumentStore`, retired with its
   generation. An `inert` subtree leaves the tree, as does all outside an
   open modal popup; a canvas something modal covers publishes nothing. No window is stated while no element is marked and every canvas and window is what the last statement read and the exchange still holds it.
10. Paint never samples a runtime or render texture a `UIImage` hands an element: it is copied once a frame
    before paint through an exchange the element reuses across copied images. A sprite or texture asset draws by asset id, through the resolvers markup images use.
11. A non-empty `title` creates one internal `popover="hint"` under the root, anchored to its owner
    with fixed UA styling, excluded from selector child counts and raising no `toggle`.
12. Parts resolve into `UIPartStyles` without layout nodes, moving no boxes. `<details>`
    orders its first direct `<summary>` (or a synthesized one hidden from selectors)
    first via `VisualOrder`, enforces `name` accordions and queues `toggle` events.
13. `<select>` reconciles selection against live `<option>`/`<optgroup>`
    children; a leading `<button>` replaces the default label and rewrites
    its `<selectedcontent>` on selection and label edits.
14. CSS transitions and `@keyframes` are the sole runtime style writers, via
    `MountUIPropertyBackend`. `stylesheets` keeps tree-order cascade:
    inline runs split at linked sheets; unlinked loaded sheets trail.
15. Mounted element and text nodes are ECS entities parented under their
    canvas via `Parent`/`Children`; `UIWorldViews`/`UITreeView` provide
    pre-order traversal and component lookups without copying. Opening the
    views walks every archetype: a pass over nodes opens them once, reads,
    then writes. Bound inline custom properties copy `inline_style` on first
    write. Each `<template>` lives as a detached ECS prototype without runtime
    components; collection reconcile clones it via
    `World::clone_entity_recursive`, attaches fresh runtime components, and
    despawns outgoing subtrees (and prototypes on unmount or document swap).
16. Cascade and `UITreeView::line_height` measure `ch`, `ex`, `normal` in the
    instance's `FontMetricsSource`; a new snapshot restyles font-measuring
    elements only, a root font size or line height change `rem`/`rlh` ones.
    Line boxes, keyframe `lh` units and `<canvas>` draw-list text snap `normal`
    line-height metrics onto device pixels (`LineHeight::resolve_on_device_pixels`);
    a new scale relays out.
17. Interaction, select, text, `value`, `dir` and child edits notify the
    selector and automatic-direction readers they affect; only elements
    whose matches flip restyle. Cell span writes invalidate layout.
18. Code dispatch collects a node's listener slots on reaching the node and calls each
    only while its slot is still there, a `once` slot removed first, holding a clone of
    the callback and no store borrow. A listener may remove itself, its node or the
    document; one added to the node being dispatched waits for the next event.
19. A line height smaller than the content area leaves the leading
    negative, so an inline box's descent may be negative and its box lie
    wholly above the baseline; a line box is the span between its boxes'
    tops and bottoms, so a `line-height` of zero lays out as a line box of
    zero height, whatever the font size; `vertical-align: top` and `bottom`
    align to the line box's top and bottom edges, extending descent or ascent.
20. `ui_semantics_system` asks an on-demand host for one more update when a
    canvas, its focus or a box in it, a run of text included, settled
    elsewhere: scripts run before layout and read a moved box one frame
    later. A write that moves no box asks for none, being drawn by the frame
    that applied it. A panel whose boxes move every tick keeps the host busy.

## Dependencies

- `acacia-ui-api` (`ecs`), `acacia-ui-core`, `acacia-ui-style`, `acacia-ui-layout`, `acacia-text`, `acacia-ui-controls`, `acacia-ui-paint`, `acacia-app`, `acacia-ecs`, `acacia-events`, `acacia-window`, `acacia-node`, `acacia-loader`, `acacia-binary`, `acacia-gpu`, `acacia-image`, `acacia-render` (`resolve_sampled`), `acacia-render2d` (optional, `asset-data`), `acacia-rhi`, `acacia-api-desc`, `acacia-core`, `acacia-curve`, `acacia-value`; `taffy`, `glam`, `postcard`, `serde`, `thiserror`, `time`, `tracing`, `uuid`, `unicode-bidi`.
- `dependency_contract` (`runtime_facing_crates_exclude_the_editor`) keeps out `acacia-editor`, `acacia-editor-host` and `acacia-editor-app`.
- Dependents: `acacia-ui`, `acacia-ui-draw`, `acacia-ui-input`, `acacia-ui-ffi`, `acacia-ui-editor`, `acacia-editor-host`, `acacia-script-host`, `acacia-runtime`, `acacia-tween`, `acacia-vfx`, `acacia-video`.

## Features

- `authoring`: `authoring` in `acacia-api-desc`, `acacia-binary`, `acacia-node`.
- `test-support`: `test_support`, `acacia-ui-compiler` and `acacia-ui-style/test-support`; for UI/editor dev-dependencies.
- `rendering2d`: `UIImage::Sprite` through `acacia-render2d`'s asset data; the 2D rendering package turns it on.

## Testing

- `src/tests/`: `systems/` (`controls/`, `bindings_ecs.rs`), `mounted/` (`template_clone.rs`), `presentation/`, `popup/`, `snapshot/`, `extension/`, `packages/`; `action_stream/listeners.rs` covers listener slots and listeners that change the tree during dispatch.
- `src/tests/systems/layout_check.rs`: every page under `tests/layout-check` (`wpt/`: box-based Web Platform Tests passing at the commit in `wpt/COMMIT`, with `LICENSE.md` and `fonts/Ahem.ttf`; `fixtures/`: expected boxes worked out by hand) is mounted at 800 by 600 with Ahem; the `data-expected-*`, `data-offset-*` and `data-total-*` of what its `checkLayout(selector)` calls name are compared at one pixel with `layout_rect` and `layout_size`.
- Steps: `breadth.acacia-ui-mount`; `breadth.acacia-ui-mount.rendering2d` (sprite images); `fast.ui-layout-check`; `viewport.canvas-pointer-mapping` (`scaled_overlay_pointer_maps_viewport_position_to_canvas_layout`).

## Entry points

- Systems under Flow, scheduled by `crates/acacia-ui/src/plugin.rs` (with `register_canvas_components` and `register_ui_element_components`); `snapshot::{capture,restore}`.
- `script`: opt-in script surface re-exporting `Document`, `Element`, `CheckVisibilityOptions`, `DomTokenList`, `CssStyleDeclaration`, `UIDrawItem`, `UIImage` and canvas types.
