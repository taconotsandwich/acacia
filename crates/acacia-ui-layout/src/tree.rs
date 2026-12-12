mod table;
mod taffy_view;

use acacia_core::Rect;
use std::collections::{HashMap, HashSet};

use crate::calc_style::{LayoutStyle, NodeCalc};
use crate::dirty::DirtyFlags;
use crate::table::{TableBox, TableGeometry};
use table::TableSlot;
use taffy_view::LayoutTreeView;

#[derive(Debug)]
pub struct UiNodeData {
    pub dom_index: u32,
    pub dirty: DirtyFlags,
    /// Revision of the rounded border size read by embedded inline boxes.
    pub size_revision: u64,
    /// Revision of the resolved first-line baseline read by embedded inline boxes.
    pub baseline_revision: u64,
    /// Explicit border-box first baseline supplied by inline formatting contexts.
    pub explicit_baseline: Option<f32>,
    /// Content-box first baseline reported by the leaf measure hook.
    pub measured_baseline: Option<f32>,
    /// Border-box first baseline resolved during the latest layout pass.
    pub resolved_baseline: Option<f32>,
}

#[derive(Debug, thiserror::Error)]
pub enum LayoutError {
    #[error("taffy error: {0}")]
    Taffy(#[from] taffy::TaffyError),
}

struct NodeSlot {
    generation: u32,
    node: Option<LayoutNode>,
}

struct LayoutNode {
    style: taffy::Style,
    calc: Option<Box<NodeCalc>>,
    establishes_fixed_containing_block: bool,
    is_top_layer: bool,
    data: UiNodeData,
    children: Vec<taffy::NodeId>,
    parent: Option<taffy::NodeId>,
    hoisted_children: Vec<taffy::NodeId>,
    cache: taffy::Cache,
    unrounded_layout: taffy::Layout,
    final_layout: taffy::Layout,
    detailed_layout_info: taffy::DetailedLayoutInfo,
    /// The part the node plays in a table, when it plays one.
    table: Option<Box<TableSlot>>,
}

pub struct LayoutTree {
    slots: Vec<NodeSlot>,
    free: Vec<usize>,
    root: Option<taffy::NodeId>,
    viewport_size: Option<[f32; 2]>,
    /// Each laid-out box with its edges on whole pixels of the root's space,
    /// as [`round_in_root_space`] puts them.
    rounded: HashMap<taffy::NodeId, taffy::Layout>,
    containing_blocks: HashMap<taffy::NodeId, taffy::NodeId>,
    changed: HashSet<taffy::NodeId>,
}

// SAFETY: `taffy::Style` contains `taffy::CompactLength`, which carries a
// `*const ()` only in its `calc()` / `fit_content_calc()` variants. The
// workspace builds `taffy` without its `calc` feature, which compiles out
// those constructors so no value of `taffy::Style` can carry a pointer at all.
// Deferred mixed `calc()` expressions live separately in `NodeCalc` as
// `Send + Sync` `CalcId` integer handles, and `UiNodeData` and all tree storage
// fields are `Send + Sync` on their own.
unsafe impl Send for LayoutTree {}
// SAFETY: see the `Send` impl above.
unsafe impl Sync for LayoutTree {}

fn encode_id(index: usize, generation: u32) -> taffy::NodeId {
    let raw = (u64::from(generation) << 32) | (index as u64 & 0xFFFF_FFFF);
    taffy::NodeId::new(raw)
}

fn decode_id(id: taffy::NodeId) -> (usize, u32) {
    let raw = u64::from(id);
    let index = (raw & 0xFFFF_FFFF) as usize;
    let generation = (raw >> 32) as u32;
    (index, generation)
}

impl LayoutTree {
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            root: None,
            viewport_size: None,
            rounded: HashMap::new(),
            containing_blocks: HashMap::new(),
            changed: HashSet::new(),
        }
    }

    fn node(&self, id: taffy::NodeId) -> &LayoutNode {
        let (index, generation) = decode_id(id);
        let slot = &self.slots[index];
        assert_eq!(slot.generation, generation, "stale layout node id");
        slot.node.as_ref().expect("layout node should exist")
    }

    fn node_mut(&mut self, id: taffy::NodeId) -> &mut LayoutNode {
        let (index, generation) = decode_id(id);
        let slot = &mut self.slots[index];
        assert_eq!(slot.generation, generation, "stale layout node id");
        slot.node.as_mut().expect("layout node should exist")
    }

    fn mark_taffy_dirty(&mut self, node: taffy::NodeId) {
        let mut cursor = Some(node);
        while let Some(id) = cursor {
            let entry = self.node_mut(id);
            entry.cache.clear();
            cursor = entry.parent;
        }
    }

    pub fn add_node(&mut self, style: impl Into<LayoutStyle>, dom_index: u32) -> taffy::NodeId {
        let (style, calc) = style.into().into_parts();
        let layout_node = LayoutNode {
            style,
            calc,
            establishes_fixed_containing_block: false,
            is_top_layer: false,
            data: UiNodeData {
                dom_index,
                dirty: DirtyFlags::all(),
                size_revision: 0,
                baseline_revision: 0,
                explicit_baseline: None,
                measured_baseline: None,
                resolved_baseline: None,
            },
            children: Vec::new(),
            parent: None,
            hoisted_children: Vec::new(),
            cache: taffy::Cache::new(),
            unrounded_layout: taffy::Layout::new(),
            final_layout: taffy::Layout::new(),
            detailed_layout_info: taffy::DetailedLayoutInfo::None,
            table: None,
        };
        let node = if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index];
            let generation = slot.generation;
            slot.node = Some(layout_node);
            encode_id(index, generation)
        } else {
            let index = self.slots.len();
            let generation = 1;
            self.slots.push(NodeSlot {
                generation,
                node: Some(layout_node),
            });
            encode_id(index, generation)
        };
        if self.root.is_none() {
            self.root = Some(node);
        }
        node
    }

    pub fn set_root(&mut self, node: taffy::NodeId) {
        self.root = Some(node);
    }

    pub fn add_child(&mut self, parent: taffy::NodeId, child: taffy::NodeId) {
        if let Some(prev) = self.node(child).parent {
            self.remove_child(prev, child);
        }
        self.node_mut(child).parent = Some(parent);
        self.node_mut(parent).children.push(child);
        self.mark_taffy_dirty(parent);
    }

    /// Replace `parent`'s children with `children`, in that order.
    ///
    /// The order children are attached in is the order the layout algorithms
    /// lay them out in, so this is how a derived visual order reaches taffy.
    pub fn set_children(&mut self, parent: taffy::NodeId, children: &[taffy::NodeId]) {
        let previous = std::mem::take(&mut self.node_mut(parent).children);
        for old_child in previous {
            self.node_mut(old_child).parent = None;
        }
        for &child in children {
            if let Some(prev) = self.node(child).parent {
                self.remove_child(prev, child);
            }
            self.node_mut(child).parent = Some(parent);
        }
        self.node_mut(parent).children = children.to_vec();
        self.mark_taffy_dirty(parent);
    }

    /// Put `child` at `index` among `parent`'s children, moving the ones at or
    /// after it along.
    ///
    /// This is what a box that is not a document node needs: a derived box
    /// belongs at one end of its owner's children, and the owner's own
    /// children keep the order the document gave them. An index past the end
    /// appends.
    pub fn insert_child_at(&mut self, parent: taffy::NodeId, index: usize, child: taffy::NodeId) {
        if let Some(prev) = self.node(child).parent {
            self.remove_child(prev, child);
        }
        let count = self.node(parent).children.len();
        self.node_mut(child).parent = Some(parent);
        self.node_mut(parent).children.insert(index.min(count), child);
        self.mark_taffy_dirty(parent);
    }

    /// Take `child` out of `parent`'s children, leaving the node itself alive.
    pub fn remove_child(&mut self, parent: taffy::NodeId, child: taffy::NodeId) {
        self.node_mut(parent).children.retain(|&entry| entry != child);
        self.node_mut(child).parent = None;
        self.mark_taffy_dirty(parent);
    }

    fn is_live(&self, id: taffy::NodeId) -> bool {
        let (index, generation) = decode_id(id);
        self.slots
            .get(index)
            .is_some_and(|slot| slot.generation == generation && slot.node.is_some())
    }

    pub fn remove_node(&mut self, node: taffy::NodeId) {
        if self.root == Some(node) {
            self.root = None;
        }
        self.rounded.remove(&node);
        if let Some(cb) = self.containing_blocks.remove(&node)
            && self.is_live(cb)
        {
            self.node_mut(cb).hoisted_children.retain(|&entry| entry != node);
        }
        self.changed.remove(&node);
        if let Some(parent) = self.node(node).parent {
            self.node_mut(parent).children.retain(|&entry| entry != node);
            self.mark_taffy_dirty(parent);
        }
        let hoisted = std::mem::take(&mut self.node_mut(node).hoisted_children);
        for child in hoisted {
            if self.containing_blocks.get(&child) == Some(&node) {
                self.containing_blocks.remove(&child);
            }
        }
        let children = std::mem::take(&mut self.node_mut(node).children);
        for child in children {
            self.node_mut(child).parent = None;
        }
        let (index, generation) = decode_id(node);
        let slot = &mut self.slots[index];
        assert_eq!(slot.generation, generation, "stale layout node id");
        slot.node = None;
        slot.generation = slot.generation.wrapping_add(1).max(1);
        self.free.push(index);
    }

    pub fn set_style(&mut self, node: taffy::NodeId, style: impl Into<LayoutStyle>) {
        let (style, calc) = style.into().into_parts();
        let entry = self.node_mut(node);
        if entry.style != style || entry.calc != calc {
            if let Some(slot) = entry.table.as_deref_mut() {
                slot.restyle(&style);
            }
            entry.style = style;
            entry.calc = calc;
            self.mark_taffy_dirty(node);
        }
    }

    /// Marks the part `node` plays in a table, or `None` for no part
    /// (CSS 2.1 §17.2). A node marked [`TableRole::Table`] lays its
    /// children out by table layout.
    ///
    /// [`TableRole::Table`]: crate::table::TableRole::Table
    pub fn set_table_box(&mut self, node: taffy::NodeId, part: Option<TableBox>) {
        let entry = self.node_mut(node);
        if entry.table.as_deref().map(|slot| slot.part) == part {
            return;
        }
        if let Some(slot) = entry.table.as_deref_mut() {
            slot.restore(&mut entry.style);
        }
        match part {
            Some(part) => match entry.table.as_deref_mut() {
                Some(slot) => {
                    slot.part = part;
                    slot.geometry = None;
                }
                None => entry.table = Some(Box::new(TableSlot::new(part, &entry.style))),
            },
            None => entry.table = None,
        }
        entry.cache.clear();
        self.mark_taffy_dirty(node);
    }

    /// The part `node` plays in a table.
    pub fn table_box(&self, node: taffy::NodeId) -> Option<TableBox> {
        self.node(node).table.as_deref().map(|slot| slot.part)
    }

    /// Where the last layout put the grid, columns, rows and cells of the
    /// table `node`.
    pub fn table_geometry(&self, node: taffy::NodeId) -> Option<&TableGeometry> {
        self.node(node).table.as_deref()?.geometry.as_deref()
    }

    pub fn set_establishes_fixed_containing_block(&mut self, node: taffy::NodeId, claims: bool) {
        let entry = self.node_mut(node);
        if entry.establishes_fixed_containing_block != claims {
            entry.establishes_fixed_containing_block = claims;
            self.mark_taffy_dirty(node);
        }
    }

    pub fn set_top_layer(&mut self, node: taffy::NodeId, top_layer: bool) {
        let entry = self.node_mut(node);
        if entry.is_top_layer != top_layer {
            entry.is_top_layer = top_layer;
            self.mark_taffy_dirty(node);
        }
    }

    pub fn containing_block(&self, node: taffy::NodeId) -> Option<taffy::NodeId> {
        self.containing_blocks.get(&node).copied()
    }

    pub fn hoisted_children(&self, node: taffy::NodeId) -> &[taffy::NodeId] {
        &self.node(node).hoisted_children
    }

    pub fn is_out_of_flow(&self, node: taffy::NodeId) -> bool {
        self.node(node).style.position.is_out_of_flow()
    }

    pub fn final_edges(&self, node: taffy::NodeId) -> (taffy::Rect<f32>, taffy::Rect<f32>, taffy::Size<f32>) {
        let layout = self.final_layout(node);
        (layout.border, layout.padding, layout.scrollbar_size)
    }

    pub fn mark_dirty(&mut self, node: taffy::NodeId, flags: DirtyFlags) {
        self.node_mut(node).data.dirty |= flags;
        if flags.intersects(DirtyFlags::LAYOUT_DIRTY) {
            self.mark_taffy_dirty(node);
        }
    }

    pub fn clear_dirty(&mut self, node: taffy::NodeId) {
        self.node_mut(node).data.dirty = DirtyFlags::empty();
    }

    pub fn is_dirty(&self, node: taffy::NodeId, flags: DirtyFlags) -> bool {
        self.node(node).data.dirty.intersects(flags)
    }

    /// Logical viewport dimensions passed into the latest layout pass, when non-zero.
    pub fn viewport_size(&self) -> Option<[f32; 2]> {
        self.viewport_size
    }

    pub fn compute(&mut self, width: f32, height: f32) {
        self.compute_with_measure(width, height, |_, _, _, _, _| taffy::Size::ZERO);
    }

    /// Compute layout, sizing leaf nodes via `measure_fn`. The closure receives
    /// taffy's standard measure arguments (known dimensions, available space,
    /// node id, node context, style) and returns the leaf's size.
    pub fn compute_with_measure<F>(&mut self, width: f32, height: f32, mut measure_fn: F)
    where
        F: FnMut(
            taffy::Size<Option<f32>>,
            taffy::Size<taffy::AvailableSpace>,
            taffy::NodeId,
            Option<&mut UiNodeData>,
            &taffy::Style,
        ) -> taffy::Size<f32>,
    {
        self.viewport_size = (width > 0.0 && height > 0.0).then_some([width, height]);
        if let Some(root) = self.root {
            let root_entry = self.node_mut(root);
            if let Some(calc) = root_entry.calc.as_deref() {
                let viewport = taffy::Size {
                    width: Some(width),
                    height: Some(height),
                };
                calc.resolve_box(&mut root_entry.style, viewport, Some(width));
            }
            let mut view = LayoutTreeView {
                tree: self,
                measure_function: |input: taffy::LayoutInput,
                                   node: taffy::NodeId,
                                   mut context: Option<&mut UiNodeData>,
                                   style: &taffy::Style| {
                    let mut output = taffy::compute_leaf_layout(
                        input,
                        style,
                        |_, _| 0.0,
                        |known, available| measure_fn(known, available, node, context.as_deref_mut(), style),
                    );
                    if output.baselines.first.is_none()
                        && let Some(data) = context
                    {
                        if let Some(baseline) = data.explicit_baseline {
                            output.baselines = taffy::Baselines::from_first(Some(baseline));
                        } else if let Some(content_baseline) = data.measured_baseline {
                            use taffy::ResolveOrZero;
                            let padding_top = style.padding.top.resolve_or_zero(input.parent_size.width, |_, _| 0.0);
                            let border_top = style.border.top.resolve_or_zero(input.parent_size.width, |_, _| 0.0);
                            output.baselines =
                                taffy::Baselines::from_first(Some(padding_top + border_top + content_baseline));
                        }
                    }
                    output
                },
            };
            taffy::compute_root_layout(
                &mut view,
                root,
                taffy::Size {
                    width: taffy::AvailableSpace::Definite(width),
                    height: taffy::AvailableSpace::Definite(height),
                },
            );
            let prev_rounded = std::mem::take(&mut self.rounded);
            let mut next_rounded = HashMap::with_capacity(prev_rounded.len());
            let mut containing_blocks = std::mem::take(&mut self.containing_blocks);
            containing_blocks.clear();
            let mut changed = std::mem::take(&mut self.changed);
            let mut resized = Vec::new();
            round_in_root_space(
                self,
                root,
                [0.0, 0.0],
                &prev_rounded,
                &mut next_rounded,
                &mut containing_blocks,
                &mut resized,
                &mut changed,
            );
            let zero = taffy::Layout::with_order(0);
            for (node, previous) in prev_rounded {
                if !next_rounded.contains_key(&node) && self.is_live(node) {
                    self.node_mut(node).final_layout = zero;
                    if previous.size != zero.size {
                        resized.push(node);
                    }
                    if previous.location != zero.location
                        || previous.size != zero.size
                        || previous.border != zero.border
                        || previous.padding != zero.padding
                    {
                        changed.insert(node);
                    }
                }
            }
            self.rounded = next_rounded;
            self.containing_blocks = containing_blocks;
            self.changed = changed;
            for node in resized {
                let data = &mut self.node_mut(node).data;
                data.size_revision = data
                    .size_revision
                    .checked_add(1)
                    .expect("layout size revision exhausted");
            }
        }
    }

    /// The direct layout parent of `node`, when attached to one.
    pub fn parent(&self, node: taffy::NodeId) -> Option<taffy::NodeId> {
        self.node(node).parent
    }

    /// Record derived border-box bounds for a structural wrapper (such as `<tr>`
    /// or `<tbody>`) whose cells are laid out directly under an ancestor grid.
    pub fn set_wrapper_layout(&mut self, node: taffy::NodeId, rect: Rect) {
        let layout = taffy::Layout {
            order: 0,
            location: taffy::Point { x: rect.x, y: rect.y },
            size: taffy::Size {
                width: rect.width,
                height: rect.height,
            },
            ..Default::default()
        };
        let previous = self.final_layout(node);
        let differed = previous.location != layout.location
            || previous.size != layout.size
            || previous.border != layout.border
            || previous.padding != layout.padding;
        self.rounded.insert(node, layout);
        self.node_mut(node).final_layout = layout;
        if differed {
            self.changed.insert(node);
        }
    }

    /// The children of `node`, in layout order.
    pub fn children(&self, node: taffy::NodeId) -> Vec<taffy::NodeId> {
        self.node(node).children.clone()
    }

    pub fn layout(&self, node: taffy::NodeId) -> Rect {
        let layout = self.final_layout(node);
        Rect {
            x: layout.location.x,
            y: layout.location.y,
            width: layout.size.width,
            height: layout.size.height,
        }
    }

    /// The box a node lays its children out in: its border box less the
    /// border and padding the last layout gave it.
    pub fn content_box(&self, node: taffy::NodeId) -> (f32, f32) {
        let layout = self.final_layout(node);
        let horizontal = layout.border.left + layout.border.right + layout.padding.left + layout.padding.right;
        let vertical = layout.border.top + layout.border.bottom + layout.padding.top + layout.padding.bottom;
        (
            (layout.size.width - horizontal).max(0.0),
            (layout.size.height - vertical).max(0.0),
        )
    }

    /// How far a node's content box sits inside its border box: the border and
    /// padding the last layout resolved on the leading edges.
    pub fn content_origin(&self, node: taffy::NodeId) -> (f32, f32) {
        let layout = self.final_layout(node);
        (
            layout.border.left + layout.padding.left,
            layout.border.top + layout.padding.top,
        )
    }

    /// Trailing border + padding resolved on `node`: right and bottom edges.
    pub fn trailing_inset(&self, node: taffy::NodeId) -> (f32, f32) {
        let layout = self.final_layout(node);
        (
            layout.border.right + layout.padding.right,
            layout.border.bottom + layout.padding.bottom,
        )
    }

    /// The box the last layout gave `node`, rounded; one the root has never
    /// reached keeps its unrounded/initial layout.
    fn final_layout(&self, node: taffy::NodeId) -> &taffy::Layout {
        match self.rounded.get(&node) {
            Some(layout) => layout,
            None => &self.node(node).final_layout,
        }
    }

    pub fn root(&self) -> Option<taffy::NodeId> {
        self.root
    }

    /// Boxes whose rounded local geometry changed since the last report.
    /// Reports accumulate across every pass of a fixed-point layout.
    pub fn take_layout_changes(&mut self) -> HashSet<taffy::NodeId> {
        std::mem::take(&mut self.changed)
    }

    pub fn node_data(&self, node: taffy::NodeId) -> &UiNodeData {
        &self.node(node).data
    }

    pub fn node_data_mut(&mut self, node: taffy::NodeId) -> &mut UiNodeData {
        &mut self.node_mut(node).data
    }

    pub fn set_explicit_baseline(&mut self, node: taffy::NodeId, baseline: Option<f32>) -> bool {
        let current = self.node(node).data.explicit_baseline;
        let changed = match (current, baseline) {
            (Some(a), Some(b)) => (a - b).abs() > f32::EPSILON,
            (None, None) => false,
            _ => true,
        };
        if changed {
            self.node_mut(node).data.explicit_baseline = baseline;
            self.mark_taffy_dirty(node);
        }
        changed
    }

    pub fn resolved_baseline(&self, node: taffy::NodeId) -> Option<f32> {
        self.node(node).data.resolved_baseline
    }
}

impl Default for LayoutTree {
    fn default() -> Self {
        Self::new()
    }
}

/// Rounds `node` and the boxes under it onto whole pixels of the root's space,
/// given where its parent's unrounded box starts in that space.
#[allow(clippy::too_many_arguments)]
fn round_in_root_space(
    tree: &LayoutTree,
    node: taffy::NodeId,
    parent: [f32; 2],
    prev_rounded: &HashMap<taffy::NodeId, taffy::Layout>,
    next_rounded: &mut HashMap<taffy::NodeId, taffy::Layout>,
    containing_blocks: &mut HashMap<taffy::NodeId, taffy::NodeId>,
    resized: &mut Vec<taffy::NodeId>,
    changed: &mut HashSet<taffy::NodeId>,
) {
    let entry = tree.node(node);
    let exact = entry.unrounded_layout;
    let x = parent[0] + exact.location.x;
    let y = parent[1] + exact.location.y;
    let (right, bottom) = (x + exact.size.width, y + exact.size.height);
    let span = |from: f32, to: f32| to.round() - from.round();
    let edges = |sides: taffy::Rect<f32>| taffy::Rect {
        left: span(x, x + sides.left),
        right: span(right - sides.right, right),
        top: span(y, y + sides.top),
        bottom: span(bottom - sides.bottom, bottom),
    };
    let mut layout = exact;
    layout.location = taffy::Point {
        x: span(parent[0], x),
        y: span(parent[1], y),
    };
    layout.size = taffy::Size {
        width: span(x, right),
        height: span(y, bottom),
    };
    layout.border = edges(exact.border);
    layout.padding = edges(exact.padding);
    layout.scrollbar_size = taffy::Size {
        width: exact.scrollbar_size.width.round(),
        height: exact.scrollbar_size.height.round(),
    };
    let previous = prev_rounded.get(&node);
    next_rounded.insert(node, layout);
    if previous.is_none_or(|previous| previous.size != layout.size) {
        resized.push(node);
    }
    if previous.is_none_or(|previous| {
        previous.location != layout.location
            || previous.size != layout.size
            || previous.border != layout.border
            || previous.padding != layout.padding
    }) {
        changed.insert(node);
    }
    if entry.style.display == taffy::Display::None {
        return;
    }
    for &child in &entry.children {
        if !tree.node(child).style.position.is_out_of_flow() {
            round_in_root_space(
                tree,
                child,
                [x, y],
                prev_rounded,
                next_rounded,
                containing_blocks,
                resized,
                changed,
            );
        }
    }
    for &hoisted in &entry.hoisted_children {
        containing_blocks.insert(hoisted, node);
        round_in_root_space(
            tree,
            hoisted,
            [x, y],
            prev_rounded,
            next_rounded,
            containing_blocks,
            resized,
            changed,
        );
    }
}
