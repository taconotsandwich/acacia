# acacia-ui-layout

The box layout of the UI: turns a computed style from `acacia-ui-style`
into a `taffy` style and runs block, flex and grid layout over a tree of
UI boxes, rounding the result onto whole pixels.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Owns `LayoutTree`, the tree `taffy` lays out, with its own generational
  node storage, per-node dirty flags, baselines and rounded geometry.
- Owns the conversion from `ComputedStyle` to `taffy::Style`
  (`computed_to_taffy`), including the CSS rules `taffy` does not model:
  `content-box` sizing, scrollbar gutters, `auto` overflow, inline
  replaced boxes (`FlowRoot` with `item_is_replaced`), non-replaced
  `display: inline` ignoring width/height/min/max/aspect-ratio/vertical
  margins/overflow/align-content, table columns and column groups
  making no box of their own and captions establishing a block
  formatting context, and which boxes contain `position: fixed`
  descendants.
- Owns the visual child order CSS `order` produces (`VisualOrder`).
- Owns CSS 2.1 §17 table layout: the grid a table's boxes form, column
  and row sizing, the collapsing border model and the placement of
  captions, row groups, rows, columns and cells.
- Holds no document, no ECS, no text shaping and no painting. Leaf sizes
  come from the caller's measure closure; `acacia-ui-mount` drives the
  tree from its mounted document.

## Layout

| Module | Responsibility |
|---|---|
| `tree` | `LayoutTree`, `UiNodeData`, `LayoutError`; `compute_with_measure`, rounding in root space, containing blocks and hoisted out-of-flow children |
| `src/tree/taffy_view.rs` | `LayoutTreeView`, the `taffy` trait implementations over the tree: dispatch to block, flex, grid and table layout, caching, `calc()` resolution and top-layer deferral |
| `src/tree/table.rs`, `src/tree/table/` | table layout: `grid` (captions, columns, row groups in display order, rows, cell slots), `sizing` (cell width bounds, automatic and fixed column widths), row heights, collapsed borders and placement |
| `table` | `TableBox`, `TableRole`, `TableFormat`, `TableCellSpec`, `CellAlign`, `TableSpans`, `table_box`, and the `TableGeometry` (with `CollapsedBorders` and `CollapsedSegment`) a laid-out table reports |
| `convert` | `computed_to_taffy`, `computed_to_taffy_for_element`, `computed_to_taffy_with_scrollbar`, `scrollbar_bar_thickness`, `establishes_fixed_containing_block` |
| `calc_style` | `LayoutStyle`: a `taffy::Style` with the mixed `calc()` lengths it defers (`NodeCalc`) |
| `order` | `VisualOrder` and `orders_children` |
| `dirty` | `DirtyFlags` and its mapping from `UiDamage` |

## Key types

- `LayoutTree`: slots addressed by `taffy::NodeId`, which packs a slot
  index and a generation. It records each node's parent, children,
  `taffy` cache, unrounded and rounded layout, and the out-of-flow boxes
  hoisted to it as their containing block.
- `LayoutStyle`: what `computed_to_taffy` returns. It derefs to
  `taffy::Style` and carries `CalcId` handles for `calc()` lengths that
  mix lengths and percentages, plus the style they were built against.
- `UiNodeData`: the per-node context the measure closure sees: the DOM
  index, `DirtyFlags`, and the explicit, measured and resolved first
  baselines with revision counters for size and baseline.
- `TableBox`: the part a node plays in a table, which the caller marks
  with `LayoutTree::set_table_box` (from `table_box` over its computed
  style and its `colspan`, `rowspan` or `span`); a node marked
  `TableRole::Table` lays out its subtree by table layout and keeps a
  `TableGeometry` (grid box, column and row tracks, row nodes, cell
  slots, and each collapsed border segment with the box side that won
  it) for paint and accessibility; `enclosing_table` finds a part's
  table.
- `VisualOrder`: the children of boxes whose visual order differs from
  source order (`order` on flex/grid containers, or explicit overrides
  such as `<details>` placing its first `<summary>` first); a box in
  source order keeps no entry.

## Flow

1. The caller builds nodes with `add_node`, `add_child` or
   `set_children`, and restyles them with `set_style`; any structural or
   style change clears the `taffy` cache of the node and its ancestors.
2. `compute_with_measure` resolves the root's deferred `calc()` against
   the viewport and runs `taffy::compute_root_layout` through
   `LayoutTreeView`. Each node resolves its deferred `calc()` against its
   containing block before layout (root-level and top-layer out-of-flow
   boxes resolve against the viewport before root out-of-flow layout) and
   its container lengths (`gap`, `fit-content()` tracks) against its inner
   size; leaves call the measure closure, which can report a content
   baseline.
3. Rounding walks the tree from the root, snapping every box edge to
   whole pixels of the root's space; hoisted children round against their
   containing block, not their static parent.
4. Boxes whose rounded geometry changed accumulate until
   `take_layout_changes`; a box that resized bumps its `size_revision`,
   a box whose first baseline changed bumps its `baseline_revision`.

## Invariants and decisions

1. `LayoutTree` is `Send` and `Sync` through an `unsafe impl`: the
   workspace builds `taffy` without its `calc` feature, so no
   `taffy::Style` holds a pointer. Mixed `calc()` lengths stay in
   `NodeCalc` as `CalcId` integers and become pixels on the node's style
   right before `taffy` reads it.
2. When a caller edits a field of a `LayoutStyle` through `DerefMut`,
   `into_parts` drops the deferred `calc()` for that field only, so an
   explicit override always wins.
3. A node id carries its slot's generation; using a removed node's id
   panics. Generations skip zero when they wrap.
4. Rounding works in the root's space, not per parent: each edge is
   rounded where it lies, and a size is the distance between rounded
   edges, so boxes that meet in exact layout still meet after rounding.
5. `VisualOrder` sorts by `(order, source index)` on flex, inline-flex,
   grid and inline-grid boxes and accepts explicit per-parent traversals
   (`record_explicit`). Layout, paint and hit testing walk the derived
   list; the document keeps its authored order for queries, selectors,
   accessibility and serialization.
6. A transform, `translate`, `scale`, `rotate`, `perspective`, `filter`
   or `backdrop-filter` makes a box the containing block of its fixed
   descendants. A top-layer box (`set_top_layer`) is passed over every
   such ancestor and is contained by the root.
7. Table layout writes each part's box relative to its own layout parent:
   a row group to the table, a row to its group, a cell to its row, a
   column to its column group. Boxes that are no table part stand in
   anonymous rows and cells, a table's first header group leads and its
   first footer group trails, and `rowspan` 0 reaches the end of its
   group. A cell's `vertical-align` grows its top padding, and the
   collapsing border model gives each cell half of each resolved border;
   both overwrite only the node's style, which `set_style` and
   `set_table_box` put back, and clear the cell's cache only when the
   value changes, so a stable table stays cached.
8. A collapsed (`visibility: collapse`) row or column is sized with the
   others and then takes no space; a cell that starts in one is hidden.
9. Block flow collapses vertical margins by CSS 2.1 §8.3.1: the root
   keeps its children's margins inside it, as do boxes that establish a
   formatting context (`overflow` other than `visible` or `clip`,
   floats, positioned boxes, `flow-root` and the inline-level and table
   displays), padding, borders, a definite height or a `min-height` that
   sets the height.
10. `DirtyFlags` has no compositing flag: `UiDamage::LAYOUT` and
    `UiDamage::PAINT` map to `LAYOUT_DIRTY` and `PAINT_DIRTY`, and a
    composited change goes to the compositor through the transition
    runtime.

## Dependencies

- `acacia-ui-style` (computed styles, `CalcId`, `UiDamage`),
  `acacia-core` (`Rect`); external `taffy`, `bitflags`, `thiserror`.
- Dependents: `acacia-ui-mount`, which owns a `LayoutTree` per mounted
  document; `acacia-ui-draw`, `acacia-ui-input`, `acacia-video`; tests
  of `acacia-ui` and `acacia-editor-ui`.

## Testing

- Unit tests in `src/tests/`: `src/tests/lib/` covers flex, grid, block
  flow, box sizing, gaps, implicit and named tracks, overflow and
  scrollbar gutters, containing blocks, rounding, `calc()`, the
  edges, parent and baseline revisions a laid-out box reports
  (`src/tests/lib/edges.rs`), table layout (`src/tests/lib/tables.rs`)
  and margin collapsing (`src/tests/lib/margins.rs`); `src/tests/order/` covers
  `VisualOrder`; `src/tests/convert.rs` covers the style conversion.
- Step: `breadth.acacia-ui-layout`.

## Entry points

None.
