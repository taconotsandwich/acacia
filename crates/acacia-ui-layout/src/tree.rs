pub mod inline;
mod leaf;
mod nodes;
mod table;
mod taffy_view;

use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Rect};
use std::collections::HashSet;

use crate::calc_style::{LayoutStyle, NodeCalc};
use crate::table::{TableBox, TableGeometry};
use inline::{InlineLayoutDelegate, InlineOutput};
use nodes::NodeStore;
use table::TableSlot;
use taffy_view::LayoutTreeView;

#[derive(Debug)]
pub struct UINodeData {
    pub entity: Entity,
    /// Revision of the border size read by embedded inline boxes.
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

struct LayoutNode {
    style: taffy::Style,
    calc: Option<Box<NodeCalc>>,
    establishes_fixed_containing_block: bool,
    is_top_layer: bool,
    data: UINodeData,
    children: Vec<taffy::NodeId>,
    parent: Option<taffy::NodeId>,
    hoisted_children: Vec<taffy::NodeId>,
    cache: taffy::Cache,
    unrounded_layout: taffy::Layout,
    final_layout: taffy::Layout,
    detailed_layout_info: taffy::DetailedLayoutInfo,
    /// The part the node plays in a table, when it plays one.
    table: Option<Box<TableSlot>>,
    /// Whether the node is an inline formatting context.
    inline_context: bool,
    /// The last line box's baseline the node's last layout as an inline
    /// formatting context gave.
    inline_last_baseline: Option<f32>,
    /// Re-entrancy guard while probing a node's own intrinsic `min-*`/`max-*`
    /// keyword limits.
    resolving_limits: bool,
    /// The box the last layout gave the node when it reached it from the
    /// root, as [`place_from_root`] found it: fractional, as layout gave it.
    /// Paint rounds edges onto device pixels; layout never does.
    placed: Option<taffy::Layout>,
    /// The pass of the tree that placed the node last.
    placed_in: u64,
    /// The box the node hung from as a hoisted box when it was placed last.
    containing_block: Option<taffy::NodeId>,
}

pub struct LayoutTree {
    nodes: NodeStore,
    next_anonymous: u32,
    root: Option<taffy::NodeId>,
    viewport_size: Option<[f32; 2]>,
    /// Each box the last layout reached from the root. A node removed since
    /// stays listed until the next layout.
    placed: Vec<taffy::NodeId>,
    /// How many layouts placed boxes from the root.
    pass: u64,
    changed: HashSet<taffy::NodeId>,
}

// SAFETY: `taffy::Style` contains `taffy::CompactLength`, which carries a
// `*const ()` only in its `calc()` / `fit_content_calc()` variants. The
// workspace builds `taffy` without its `calc` feature, which compiles out
// those constructors so no value of `taffy::Style` can carry a pointer at all.
// Deferred mixed `calc()` expressions live separately in `NodeCalc` as
// `Send + Sync` `CalcId` integer handles, and `UINodeData` and all tree storage
// fields are `Send + Sync` on their own.
unsafe impl Send for LayoutTree {}
// SAFETY: see the `Send` impl above.
unsafe impl Sync for LayoutTree {}

/// Convert an ECS [`Entity`] to its [`taffy::NodeId`] key.
#[inline]
pub fn entity_to_node_id(entity: Entity) -> taffy::NodeId {
    taffy::NodeId::new((u64::from(entity.generation()) << 32) | u64::from(entity.index()))
}

/// Recover the [`Entity`] key stored inside a [`taffy::NodeId`].
#[inline]
pub fn node_id_to_entity(id: taffy::NodeId) -> Entity {
    let raw = u64::from(id);
    Entity::new(raw as u32, (raw >> 32) as u32)
}

impl LayoutTree {
    pub fn new() -> Self {
        Self {
            nodes: NodeStore::default(),
            next_anonymous: 1,
            root: None,
            viewport_size: None,
            placed: Vec::new(),
            pass: 0,
            changed: HashSet::new(),
        }
    }

    #[inline]
    fn node(&self, id: taffy::NodeId) -> &LayoutNode {
        self.nodes.get(node_id_to_entity(id)).expect("stale layout node id")
    }

    #[inline]
    fn node_mut(&mut self, id: taffy::NodeId) -> &mut LayoutNode {
        self.nodes.get_mut(node_id_to_entity(id)).expect("stale layout node id")
    }

    fn new_layout_node(style: impl Into<LayoutStyle>, entity: Entity) -> LayoutNode {
        let (style, calc) = style.into().into_parts();
        LayoutNode {
            style,
            calc,
            establishes_fixed_containing_block: false,
            is_top_layer: false,
            data: UINodeData {
                entity,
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
            inline_context: false,
            inline_last_baseline: None,
            resolving_limits: false,
            placed: None,
            placed_in: 0,
            containing_block: None,
        }
    }

    /// Insert a layout node keyed directly by `entity`.
    pub fn add_node(&mut self, style: impl Into<LayoutStyle>, entity: Entity) -> taffy::NodeId {
        assert!(
            !self.nodes.contains(entity),
            "duplicate layout node for entity {entity:?}"
        );
        self.nodes.insert(entity, Self::new_layout_node(style, entity));
        let node = entity_to_node_id(entity);
        if self.root.is_none() {
            self.root = Some(node);
        }
        node
    }

    /// Insert an anonymous or derived layout node (such as an inline context,
    /// `::before`/`::after` box, or anonymous table wrapper) owned by `owner`.
    /// Uses generation 0 so its key never collides with live ECS entities.
    pub fn add_anonymous_node(&mut self, style: impl Into<LayoutStyle>, owner: Entity) -> taffy::NodeId {
        let id = self.next_anonymous;
        self.next_anonymous = self
            .next_anonymous
            .checked_add(1)
            .expect("anonymous layout node ids exhausted");
        let key = Entity::new(id, 0);
        debug_assert_ne!(key, Entity::PLACEHOLDER);
        self.nodes.insert(key, Self::new_layout_node(style, owner));
        let node = entity_to_node_id(key);
        if self.root.is_none() {
            self.root = Some(node);
        }
        node
    }

    /// Whether `node` is currently present in this layout tree.
    pub fn contains(&self, node: taffy::NodeId) -> bool {
        self.is_live(node)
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
        self.mark_dirty(parent);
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
        self.mark_dirty(parent);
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
        self.mark_dirty(parent);
    }

    /// Take `child` out of `parent`'s children, leaving the node itself alive.
    pub fn remove_child(&mut self, parent: taffy::NodeId, child: taffy::NodeId) {
        self.node_mut(parent).children.retain(|&entry| entry != child);
        self.node_mut(child).parent = None;
        self.mark_dirty(parent);
    }

    fn is_live(&self, id: taffy::NodeId) -> bool {
        self.nodes.contains(node_id_to_entity(id))
    }

    pub fn remove_node(&mut self, node: taffy::NodeId) {
        if self.root == Some(node) {
            self.root = None;
        }
        let entry = self.node_mut(node);
        let containing_block = entry.containing_block;
        let parent = entry.parent;
        let hoisted = std::mem::take(&mut entry.hoisted_children);
        if let Some(cb) = containing_block
            && let Some(entry) = self.nodes.get_mut(node_id_to_entity(cb))
        {
            entry.hoisted_children.retain(|&entry| entry != node);
        }
        self.changed.remove(&node);
        if let Some(parent) = parent {
            self.node_mut(parent).children.retain(|&entry| entry != node);
            self.mark_dirty(parent);
        }
        for child in hoisted {
            if let Some(entry) = self.nodes.get_mut(node_id_to_entity(child))
                && entry.containing_block == Some(node)
            {
                entry.containing_block = None;
            }
        }
        let children = std::mem::take(&mut self.node_mut(node).children);
        for child in children {
            self.node_mut(child).parent = None;
        }
        self.nodes
            .remove(node_id_to_entity(node))
            .expect("stale layout node id");
    }

    pub fn set_style(&mut self, node: taffy::NodeId, style: impl Into<LayoutStyle>) {
        let (style, mut calc) = style.into().into_parts();
        let entry = self.node_mut(node);
        if let (Some(next), Some(previous)) = (calc.as_deref_mut(), entry.calc.as_deref()) {
            next.keep_anchored(previous);
        }
        if entry.style != style || entry.calc != calc {
            if let Some(slot) = entry.table.as_deref_mut() {
                slot.restyle(&style);
            }
            entry.style = style;
            entry.calc = calc;
            self.mark_dirty(node);
        }
    }

    /// Sets what each of `node`'s insets that reads an `anchor()` measured to,
    /// in pixels or `auto` where the declaration is invalid at computed-value
    /// time; `None` leaves a side to its own expression. Only a side whose
    /// inset is a deferred expression takes a measure, and only while the box
    /// is out of flow; a restyle that changes the side's expression drops it.
    /// Reports whether any side changed, which clears the caches above.
    pub fn set_anchored_insets(
        &mut self,
        node: taffy::NodeId,
        measured: taffy::Rect<Option<taffy::LengthPercentageAuto>>,
    ) -> bool {
        let Some(calc) = self.node_mut(node).calc.as_deref_mut() else {
            return false;
        };
        let changed = calc.set_anchored(measured);
        if changed {
            self.mark_dirty(node);
        }
        changed
    }

    /// Sets what each of `node`'s sizing or margin slots that reads an
    /// `anchor-size()` measured to. Reports whether any slot changed.
    pub fn set_anchored_sizes(&mut self, node: taffy::NodeId, measured: crate::AnchoredSizes) -> bool {
        let Some(calc) = self.node_mut(node).calc.as_deref_mut() else {
            return false;
        };
        let changed = calc.set_anchored_sizes(measured);
        if changed {
            self.mark_dirty(node);
        }
        changed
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
        self.mark_dirty(node);
    }

    /// The table `node` is a part of: the nearest layout ancestor marked
    /// as a table.
    pub fn enclosing_table(&self, node: taffy::NodeId) -> Option<taffy::NodeId> {
        let mut cursor = self.node(node).parent;
        while let Some(parent) = cursor {
            let entry = self.node(parent);
            if entry
                .table
                .as_deref()
                .is_some_and(|slot| matches!(slot.part.role, crate::table::TableRole::Table(_)))
            {
                return Some(parent);
            }
            cursor = entry.parent;
        }
        None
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
            self.mark_dirty(node);
        }
    }

    pub fn set_top_layer(&mut self, node: taffy::NodeId, top_layer: bool) {
        let entry = self.node_mut(node);
        if entry.is_top_layer != top_layer {
            entry.is_top_layer = top_layer;
            self.mark_dirty(node);
        }
    }

    pub fn containing_block(&self, node: taffy::NodeId) -> Option<taffy::NodeId> {
        self.nodes.get(node_id_to_entity(node))?.containing_block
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

    /// Have the next pass lay `node` out again: drop the cached layout of
    /// the node and of every ancestor, whose sizes can depend on it.
    pub fn mark_dirty(&mut self, node: taffy::NodeId) {
        let mut cursor = Some(node);
        while let Some(id) = cursor {
            let entry = self.node_mut(id);
            entry.cache.clear();
            cursor = entry.parent;
        }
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
    /// node id, node context, style) and returns the leaf's size. An inline
    /// formatting context laid out this way has no lines.
    pub fn compute_with_measure<F>(&mut self, width: f32, height: f32, measure_fn: F)
    where
        F: FnMut(
            taffy::Size<Option<f32>>,
            taffy::Size<taffy::AvailableSpace>,
            taffy::NodeId,
            Option<&mut UINodeData>,
            &taffy::Style,
        ) -> taffy::Size<f32>,
    {
        self.compute_root(width, height, &mut MeasureOnly(measure_fn));
    }

    fn compute_root<D: InlineLayoutDelegate + ?Sized>(&mut self, width: f32, height: f32, delegate: &mut D) {
        self.viewport_size = (width > 0.0 && height > 0.0).then_some([width, height]);
        if let Some(root) = self.root {
            let viewport = taffy::Size {
                width: Some(width),
                height: Some(height),
            };
            let available = taffy::Size {
                width: taffy::AvailableSpace::Definite(width),
                height: taffy::AvailableSpace::Definite(height),
            };
            let mut view = LayoutTreeView { tree: self, delegate };
            view.resolve_node_box(root, viewport, available);
            taffy::compute_root_layout(&mut view, root, available);
            self.pass = self.pass.checked_add(1).expect("layout passes exhausted");
            let pass = self.pass;
            let placed_before = std::mem::take(&mut self.placed);
            let mut placing = Placing {
                placed: Vec::with_capacity(placed_before.len()),
                resized: Vec::new(),
                changed: std::mem::take(&mut self.changed),
            };
            place_from_root(self, root, Hung::Root, &mut placing);
            let Placing {
                placed,
                mut resized,
                mut changed,
            } = placing;
            let zero = taffy::Layout::with_order(0);
            for node in placed_before {
                let Some(entry) = self.nodes.get_mut(node_id_to_entity(node)) else {
                    continue;
                };
                if entry.placed_in == pass {
                    continue;
                }
                let Some(previous) = entry.placed.take() else {
                    continue;
                };
                entry.containing_block = None;
                entry.final_layout = zero;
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
            self.placed = placed;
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

    /// The children of `node`, in layout order.
    pub fn children(&self, node: taffy::NodeId) -> Vec<taffy::NodeId> {
        self.node(node).children.clone()
    }

    pub fn layout(&self, node: taffy::NodeId) -> Rect {
        let layout = self.final_layout(node);
        acacia_core::engine::rect(
            layout.location.x,
            layout.location.y,
            layout.size.width,
            layout.size.height,
        )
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

    /// The box the last layout gave `node`; one the root has never reached
    /// keeps its initial layout.
    fn final_layout(&self, node: taffy::NodeId) -> &taffy::Layout {
        let entry = self.node(node);
        entry.placed.as_ref().unwrap_or(&entry.final_layout)
    }

    pub fn root(&self) -> Option<taffy::NodeId> {
        self.root
    }

    /// Boxes whose local geometry changed since the last report.
    /// Reports accumulate across every pass of a fixed-point layout.
    pub fn take_layout_changes(&mut self) -> HashSet<taffy::NodeId> {
        std::mem::take(&mut self.changed)
    }

    pub fn node_data(&self, node: taffy::NodeId) -> &UINodeData {
        &self.node(node).data
    }

    pub fn node_data_mut(&mut self, node: taffy::NodeId) -> &mut UINodeData {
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
            self.mark_dirty(node);
        }
        changed
    }

    pub fn resolved_baseline(&self, node: taffy::NodeId) -> Option<f32> {
        self.node(node).data.resolved_baseline
    }
}

/// A delegate made of a measure closure alone.
struct MeasureOnly<F>(F);

impl<F> InlineLayoutDelegate for MeasureOnly<F>
where
    F: FnMut(
        taffy::Size<Option<f32>>,
        taffy::Size<taffy::AvailableSpace>,
        taffy::NodeId,
        Option<&mut UINodeData>,
        &taffy::Style,
    ) -> taffy::Size<f32>,
{
    fn measure(
        &mut self,
        known: taffy::Size<Option<f32>>,
        available: taffy::Size<taffy::AvailableSpace>,
        node: taffy::NodeId,
        data: Option<&mut UINodeData>,
        style: &taffy::Style,
    ) -> taffy::Size<f32> {
        (self.0)(known, available, node, data, style)
    }

    fn layout_inline(&mut self, _context: &mut inline::InlineContext<'_, '_, '_>) -> InlineOutput {
        InlineOutput::default()
    }
}

impl Default for LayoutTree {
    fn default() -> Self {
        Self::new()
    }
}

/// What placing boxes from the root gathers: each box reached, in the order
/// it was reached, the ones whose size changed and the ones whose box did.
struct Placing {
    placed: Vec<taffy::NodeId>,
    resized: Vec<taffy::NodeId>,
    changed: HashSet<taffy::NodeId>,
}

/// How [`place_from_root`] came to a box.
#[derive(Clone, Copy)]
enum Hung {
    Root,
    /// As a child, which places an in-flow box only.
    Child,
    /// As a box hoisted to the containing block named.
    Hoisted(taffy::NodeId),
}

/// Records the box layout gave `node` and every box under it that the root
/// reaches, each hoisted box against the containing block it hangs from, and
/// notes the ones that moved or resized since the layout before.
///
/// Boxes keep the fractions layout gave them: rounding happens once, when
/// paint snaps edges onto device pixels.
fn place_from_root(tree: &mut LayoutTree, node: taffy::NodeId, hung: Hung, placing: &mut Placing) {
    let pass = tree.pass;
    let entry = tree.node_mut(node);
    if matches!(hung, Hung::Child) && entry.style.position.is_out_of_flow() {
        return;
    }
    let layout = entry.unrounded_layout;
    let previous = entry.placed.replace(layout);
    entry.placed_in = pass;
    entry.containing_block = match hung {
        Hung::Hoisted(containing_block) => Some(containing_block),
        Hung::Root | Hung::Child => None,
    };
    placing.placed.push(node);
    if previous.is_none_or(|previous| previous.size != layout.size) {
        placing.resized.push(node);
    }
    if previous.is_none_or(|previous| {
        previous.location != layout.location
            || previous.size != layout.size
            || previous.border != layout.border
            || previous.padding != layout.padding
    }) {
        placing.changed.insert(node);
    }
    if entry.style.display == taffy::Display::None {
        return;
    }
    let children = entry.children.len();
    let hoisted = entry.hoisted_children.len();
    for index in 0..children {
        let child = tree.node(node).children[index];
        place_from_root(tree, child, Hung::Child, placing);
    }
    for index in 0..hoisted {
        let child = tree.node(node).hoisted_children[index];
        place_from_root(tree, child, Hung::Hoisted(node), placing);
    }
}
