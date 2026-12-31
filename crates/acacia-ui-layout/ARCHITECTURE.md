# acacia-ui-layout

The box layout of the UI: turns a computed style from `acacia-ui-style`
into a `taffy` style and runs block, flex and grid layout over a tree of
UI boxes, keeping the fractional positions and sizes it gives.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Owns `LayoutTree`, the tree `taffy` lays out, with `Entity`-keyed node
  storage, baselines and placed geometry.
- Owns the conversion from `ComputedStyle` to `taffy::Style`
  (`computed_to_taffy`), with the CSS rules `taffy` does not model:
  `content-box` sizing, scrollbar gutters, `auto` overflow, inline
  replaced boxes (`FlowRoot`), what non-replaced `display: inline`
  ignores, table columns and captions, and fixed containing blocks.
- Owns the visual child order CSS `order` produces (`VisualOrder`).
- Owns CSS 2.1 §17 table layout: the grid a table's boxes form, column
  and row sizing, the collapsing border model and the placement of
  captions, row groups, rows, columns and cells.
- Owns where inline formatting contexts (CSS 2.1 §9.4.2) sit in the pass:
  their container's width, or their content width while a shrink-wrapping
  parent measures them; atomic inlines shrunk to fit, floats beside lines.
- Holds no document, no ECS, no text shaping and no painting. Leaf sizes
  and line breaking come from the caller (`acacia-ui-mount`).

## Layout

| Module | Responsibility |
|---|---|
| `tree`, `src/tree/nodes.rs` | `LayoutTree`, `UINodeData`, `LayoutError`; `compute_with_measure`, placing boxes from the root, containing blocks and hoisted out-of-flow children; `NodeStore`, the nodes by the index of their key |
| `src/tree/inline.rs` | `InlineLayoutDelegate`, `InlineContext`, `InlineWidth`, `InlineOutput`, `AtomicLayout`; `compute_with_inline` and inline context layout |
| `src/tree/taffy_view.rs`, `leaf.rs` | `LayoutTreeView`, `taffy` trait impls (dispatch, caching, `calc()`, top-layer deferral) and leaf/replaced sizing |
| `src/tree/table.rs`, `src/tree/table/` | table layout: `grid` (captions, columns, row groups in display order, rows, cell slots), `sizing` (cell width bounds, automatic and fixed column widths), row heights, collapsed borders and placement |
| `table` | `TableBox`, `TableRole`, `TableFormat`, `TableCellSpec`, `CellAlign`, `TableSpans`, `table_box`, and the `TableGeometry` (with `CollapsedBorders` and `CollapsedSegment`) a laid-out table reports |
| `convert` | `computed_to_taffy`, `computed_to_taffy_for_element`, `scrollbar_bar_thickness`, `establishes_fixed_containing_block` |
| `calc_style` | `LayoutStyle`: a `taffy::Style` with deferred mixed `calc()` lengths and intrinsic/`stretch` `min`/`max` limits (`NodeCalc`), and measured `anchor()` insets |
| `order` | `VisualOrder` and `orders_children` |
| `dirty` | `DirtyFlags` and its mapping from `UIDamage` |

## Key types

- `LayoutTree`: `Entity`-keyed nodes addressed by `taffy::NodeId` (encoding
  `Entity` bits, generation 0 reserved for anonymous boxes), each with its
  parent, children, `taffy` cache, layout, placed box, containing block and hoisted out-of-flow boxes.
  `NodeStore` holds them in pages by key index, one table for entities and one for anonymous ids.
- `LayoutStyle`: what `computed_to_taffy` returns. It derefs to
  `taffy::Style` and carries `CalcId` handles for `calc()` lengths that
  mix lengths and percentages, plus the style they were built against.
- `UINodeData`: the per-node context the measure closure sees: the owning
  `Entity` and the explicit, measured and resolved first baselines with
  revision counters for size and baseline.
- `TableBox`: the part a node plays in a table (`set_table_box`); a
  `TableRole::Table` node lays out its subtree by table layout and keeps
  a `TableGeometry` (grid box, tracks, rows, cell slots, collapsed border
  segments) for paint and accessibility, found by `enclosing_table`.
- `InlineLayoutDelegate`: what lays out leaves (`measure`) and the lines
  of a node marked with `set_inline_context` (`layout_inline`), through an
  `InlineContext` that lays out and places the node's atomic children and
  reports the floats beside a line (`float_band`).
- `VisualOrder`: the children of boxes whose visual order differs from
  source order (`order` on flex/grid containers, or explicit overrides
  such as `<details>` putting its first `<summary>` first).

## Flow

1. The caller builds nodes with `add_node`, `add_child` or `set_children` and restyles them with `set_style`;
   a structural or style change clears the `taffy` cache of the node and its ancestors, as `mark_dirty` does.
2. `compute_with_inline` (or `compute_with_measure`, a delegate with no lines) resolves the root's deferred
   `calc()` against the viewport and runs `taffy::compute_root_layout` through `LayoutTreeView`. Each node
   resolves its `calc()` against its containing block and intrinsic `min`/`max`
   limits by an uncached content-size probe before layout (root-level and
   top-layer out-of-flow boxes against the viewport) and its container lengths against its inner size; leaves call `measure`,
   which can report a content baseline; an inline context calls
   `layout_inline` at a definite, fit-content, min- or max-content width.
3. A walk from the root places every box it reaches where layout put it;
   hoisted children are placed against their containing block, not their static parent.
4. Boxes whose geometry changed accumulate until `take_layout_changes`; a box that resized bumps
   its `size_revision`, a box whose first baseline changed bumps its `baseline_revision`.

## Invariants and decisions

1. `LayoutTree` is `Send` and `Sync` through an `unsafe impl`: `taffy`
   is built without its `calc` feature, so no `taffy::Style` holds a
   pointer. Mixed `calc()` lengths stay in `NodeCalc` as `CalcId`s and
   become pixels on the node's style right before `taffy` reads it.
2. When a caller edits a field of a `LayoutStyle` through `DerefMut`,
   `into_parts` drops the deferred `calc()` for that field only, so an
   explicit override always wins.
3. Using a removed node's id panics; anonymous ids use generation 0. A layout pass reads each node many
   times, so a read indexes a page and hashes nothing; a page lives while it holds a node. Only a node
   whose index a later generation of the entity took while it was live is kept in a map.
4. Layout never rounds: every position, size, border and padding keeps
   its fractions; paint alone snaps box edges onto device pixels.
5. `VisualOrder` sorts by `(order, source index)` on flex and grid boxes
   and accepts explicit traversals (`record_explicit`). Layout, paint and
   hit testing walk it; the document keeps its authored order.
6. A transform, `translate`, `scale`, `rotate`, `perspective`, `filter`
   or `backdrop-filter` makes a box the containing block of its fixed
   descendants. A top-layer box (`set_top_layer`) is passed over every
   such ancestor and is contained by the root.
7. Table layout writes each part's box relative to its own layout parent: a row group to
   the table, a row to its group, a cell to its row, a column to its column group. Boxes
   that are no table part stand in anonymous rows and cells, a table's first header
   group leads and its first footer group trails, and `rowspan` 0 reaches the end of its
   group. A cell's `vertical-align` grows its top padding, and the collapsing border
   model gives each cell half of each resolved border; both overwrite only the node's
   style, which `set_style` and `set_table_box` put back, and clear the cell's cache
   only when the value changes, so a stable table stays cached.
8. A collapsed (`visibility: collapse`) row or column is sized with the
   others and then takes no space; a cell that starts in one is hidden.
9. Block flow collapses margins by CSS 2.1 §8.3.1; the root, padding,
   borders, a definite or `min-height`-set height and formatting context
   roots (`overflow` other than `visible` or `clip`, floats, positioned,
   flow-root, inline-level and table boxes) keep a child's margins in.
10. `DirtyFlags` has no compositing flag: `UIDamage::LAYOUT` and
    `UIDamage::PAINT` map to `LAYOUT_DIRTY` and `PAINT_DIRTY`.
11. An atomic inline box is laid out in full even while its context is
    only measured, as taffy does for a flex item's baseline: the line
    aligns to its last line box. An inline context in a block formatting
    context with floats skips the cache: the floats shorten its lines.
12. An out-of-flow box uses measured `anchor()` (`set_anchored_insets`) and
    `anchor-size()` (`set_anchored_sizes`), else fallback or `auto`.

## Dependencies

- `acacia-ui-style` (computed styles, `CalcId`, `UIDamage`),
  `acacia-core` (`Entity`, `Rect`); external `taffy`, `bitflags`, `thiserror`;
  `criterion` and `acacia-benchmark-support` for the benchmark.
- Dependents: `acacia-ui-mount` (a `LayoutTree` per mounted document),
  `acacia-ui-draw`, `acacia-ui-input`, `acacia-video`; tests of
  `acacia-ui` and `acacia-editor-ui`.

## Testing

- Unit tests in `src/tests/`: `src/tests/lib/` covers flex, grid, block
  flow, box sizing, tracks, overflow, gutters, containing blocks,
  fractional boxes, `calc()`, box edges (`edges.rs`), tables (`tables.rs`),
  margin collapsing (`margins.rs`), inline contexts (`inline.rs`),
  intrinsic limits (`intrinsic_limits.rs`) and measured `anchor()` insets (`anchored.rs`);
  `src/tests/order/` covers `VisualOrder`; `src/tests/convert.rs` the
  style conversion.
- `benches/ui_layout.rs` (target `ui-layout`) counts a cold layout of
  paragraphs and tables, with text as word widths: layout, not shaping.
- Step: `breadth.acacia-ui-layout`.

## Entry points

None.
