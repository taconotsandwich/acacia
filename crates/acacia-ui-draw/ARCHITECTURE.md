# acacia-ui-draw

Walks every mounted UI canvas in CSS paint order and writes the frame's
batches, clips, layers and canvas entries into the draw lists
`acacia-ui-paint` uploads.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Runs `ui_paint_system` once per frame: clears and refills
  `UIDrawList`, `UIOverlayDrawList`, `UIScreenCameraDrawList` and
  `UIWorldSpaceDrawList` from the `UIDocumentStore`.
- Turns computed style and layout into primitives: backgrounds,
  borders, border images, outlines, shadows, text runs and decorations,
  selection, vector paths and images, replaced images, scrollbars and
  native controls.
- Decides stacking order, clip nesting and which subtrees are isolated
  into layers for opacity, filters, masks, blends and backdrop reads.
- Draws script `<canvas>` content and canvases mounted at an element of
  another canvas.
- Holds no GPU state and no layout: geometry helpers and the geometry
  cache come from `acacia-ui-mount`.

## Layout

| Module | Responsibility |
|---|---|
| `src/system.rs` | `ui_paint_system`: the per-frame walk over canvases |
| `src/builder.rs` | `DrawListBuilder`: open clips and layers, view slots, gradients |
| `src/stacking.rs` | Appendix E paint order, stacking contexts, layer isolation |
| `src/cache.rs` | per-node geometry caching, a field's text and selection at the scroll its caret derives, across and down, the selection cut to the field's clip, full-box `ControlPartGeometry` emission, content sources, mask and effect chains, the edges of a sliced inline box (`box-decoration-break: slice`) on its first and last fragments only, and the surfaces of the inline boxes an element's `::before`/`::after` forms in its lines, emitted with the element's own |
| `src/geometry.rs` | node geometry emission and replay with opacity |
| `src/background.rs`, `src/border.rs`, `src/nine_slice.rs` | backgrounds, borders, border images |
| `src/table.rs` | table painting: the table's background and borders on its grid box, no borders of their own on rows, row groups and columns, collapsed border segments painted by the cells in the winning side's colour and style, and nothing around an empty cell under `empty-cells: hide` |
| `src/outline.rs`, `src/decoration.rs`, `src/glyphs.rs` | outlines, text decoration, glyph fills and strokes |
| `src/generated_text.rs`, `src/selection.rs` | generated boxes, editor selection outline |
| `src/path.rs`, `src/vector.rs` | SVG shape/path tessellation (`viewBox`, caps/joins) and vector `<img>` drawings |
| `src/draw.rs` | script `<canvas>` draw lists (snapping `line-height: normal` to the canvas `device_ratio`) |
| `src/mount.rs` | canvases mounted at an element of their host |
| `src/tests/test_support/` | `test_support` helpers behind `test-support` |

## Key types

- `ui_paint_system`: the one public system.
- `DrawListBuilder` (crate private): the walk's open clip path, layer
  path and the transforms a canvas asked for.
- `Painted` (crate private resource): what the last paint drew from
  (`DrawnFrom`) and what it left.

## Flow

1. Shape script draw lists, place the glyphs of lists and documents again
   when the atlas moved or emptied them, resolve vector images
   and share `-acacia-hit-test-alpha` coverage. Each marks the element
   whose picture it changed.
2. When nothing the last paint drew from moved (invariant 10), keep
   `UIDrawList`, write each window canvas's entry from the canvas and
   the span it drew, sort the entry lists and stop.
3. Split the store's canvases into the ones a window holds and the
   placed mounted canvases (`Mounts::split`), then walk each window
   canvas through `DrawListBuilder`, opening a surface layer for camera
   and world canvases. A host's walk draws each mounted canvas at its
   element.
4. Push one `UICanvasDrawEntry` per canvas into the list for its render
   mode, append world text, and replace `UIDrawList` with the result.
5. Sort each entry list by sort layer, then sort order, clear
   `PAINT_DIRTY` on every element walked and keep what was drawn from.

## Invariants and decisions

1. Paint follows the seven steps of CSS 2.1 Appendix E. A subtree is
   isolated into a layer only when its effect chain is not empty, it
   is promoted, or it is a backdrop root a descendant reads.
2. Paint reads each canvas through `UIWorldViews` and
   `MountedUIInstance::paint_parts(&views)`, splitting read-only `UITreeView`
   access from `&mut GeometryCache`. Node geometry is cached and replayed; a
   node is emitted again only when it carries `PAINT_DIRTY` or its containing
   block width changed. Geometry that promotion, a material or CSS opacity
   could isolate or rescale is cached at full opacity and the opacity
   applied on replay.
3. A derived box (`::before`/`::after`) has no ECS element entity, so it is never
   cached and is emitted each time its stacking step is drawn, participating
   in all seven Appendix E steps and layer isolation (`opacity`, filters,
   blends, masks, `clip-path`, transforms). Generated content laid out in
   its element's lines is not a derived box: its inline box is cached and
   drawn with that element, after the element's own surfaces.
4. A canvas mounted at an element is drawn only inside its host, under
   the host's open clips; one with no place there is drawn nowhere. Open
   popups draw over their canvas; a modal `<dialog>` paints its viewport
   `::backdrop` immediately before the dialog itself.
5. Paint never removes a canvas from the `UIDocumentStore`: mounted
   canvases are borrowed in place beside the window canvases. Removing
   and inserting one would retire its accessibility ids as for a first
   mount.
6. Each canvas owns a block of views: its own first, then one per
   distinct transform its batches asked for. Slot zero is always the
   untransformed view.
7. How far a filter reads outside a box is asked of `acacia-ui-style`,
   not worked out here.
8. The selection outline reads the editor's `UIDebugHighlight`
   resource; without it the step does nothing.
9. Comma-separated `background-*` layers emit back-to-front into
   `NodeGeometry::background_layers`, each resolving its own origin,
   size, position, repeat and `background-clip`; `background-color`
   clips to the bottom-most layer's `background-clip`.
10. A paint keeps the last paint's batches only when each of these is
    as that paint read it: every canvas's `UIPlacementMark`, mount place
    and popup viewport, the editor's highlight, the opacities the
    compositor carries and the batch count of `UIDrawList`; and no
    element it walked carries `PAINT_DIRTY` or `SEMANTICS_DIRTY`.
    Whatever else reaches the picture marks an element. The draw list
    is one structure, so one canvas that changed repaints them all, but
    `changed_windows` asks the same of each canvas and names its window.

## Dependencies

- `acacia-ui-paint` (draw list records), `acacia-ui-mount` (document
  store, geometry cache, box and image geometry), `acacia-ui-layout`,
  `acacia-ui-style`, `acacia-text`, `acacia-ui-core`,
  `acacia-ui-api`, `acacia-loader`, `acacia-window`, `acacia-ecs`,
  `acacia-core`, `taffy`, `svgtypes`, `lyon_tessellation`.
- In tests only: `acacia-events`, for the event queue a test publishes
  UI actions into, and `acacia-app` for canvas sort layers and orders.
- Must not depend on `acacia-editor`, `acacia-editor-host` or
  `acacia-editor-app` (`runtime_facing_crates_exclude_the_editor` in
  `dependency_contract`).
- Dependents: `acacia-ui`; `acacia-ui-editor` and
  `acacia-ui-shader-aot` in tests.

## Features

- `test-support`: exposes `test_support` with draw list, popup, layer,
  mask and text fixtures; turned on by the `acacia-ui` dev-dependency.

## Testing

- `src/tests/lib/`: one file per paint concern (stacking, clips,
  layers, masks, filters, blends, text, transforms, retained
  collections, window partition and more), built through
  `acacia-ui-mount` test systems with no GPU.
  `src/tests/lib/canvas_mount.rs` also checks that a mounted canvas
  keeps, across paints, the listeners a click then reaches and its
  accessibility ids.
- Step: `breadth.acacia-ui-draw`.

## Entry points

- `ui_paint_system` in `PreRender` and `changed_windows` at the end of
  `LateUpdate`, both run by `crates/acacia-ui/src/plugin.rs`.
