use std::collections::{HashMap, HashSet};

use taffy::TraversePartialTree as _;

use crate::dirty::DirtyFlags;

#[derive(Debug, Clone, Copy)]
pub struct LayoutResult {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug)]
pub struct UiNodeData {
    pub dom_index: u32,
    pub dirty: DirtyFlags,
    /// Revision of the rounded border size read by embedded inline boxes.
    pub size_revision: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum LayoutError {
    #[error("taffy error: {0}")]
    Taffy(#[from] taffy::TaffyError),
}

pub struct LayoutTree {
    inner: taffy::TaffyTree<UiNodeData>,
    root: Option<taffy::NodeId>,
    /// Each laid-out box with its edges on whole pixels of the root's space,
    /// as [`round_in_root_space`] puts them.
    rounded: HashMap<taffy::NodeId, taffy::Layout>,
    changed: HashSet<taffy::NodeId>,
}

// SAFETY: taffy 0.8 packed the length types into `CompactLength`, a tagged
// `*const ()`, which makes `taffy::Style` — and so `TaffyTree` — neither `Send`
// nor `Sync` even though the tree is otherwise plain owned data with no
// interior mutability. That pointer holds a real address in exactly one
// variant, `calc()`, where it is an opaque application-supplied handle; every
// other variant packs an f32 and a tag, or just a tag, into the pointer's bits.
//
// The workspace builds taffy without its `calc` feature, which compiles out
// `CompactLength::calc` — the only constructor that stores an address — so no
// value of these types can carry a pointer at all. The tagged pointer is then
// pure integer payload, and the tree is safe to move and share between
// threads. `UiNodeData` is `Send + Sync` on its own.
//
// Re-enabling `calc` invalidates this, and must be paired with a real `Send`
// story for the handles it would introduce.
unsafe impl Send for LayoutTree {}
// SAFETY: see the `Send` impl above.
unsafe impl Sync for LayoutTree {}

impl LayoutTree {
    pub fn new() -> Self {
        let mut inner = taffy::TaffyTree::new();
        // Taffy rounds a box's offset from its parent on its own but its size
        // in the root's space, so boxes under a parent at a fraction of a
        // pixel round apart; the tree rounds both in the root's space instead.
        inner.disable_rounding();
        Self {
            inner,
            root: None,
            rounded: HashMap::new(),
            changed: HashSet::new(),
        }
    }

    pub fn add_node(&mut self, style: taffy::Style, dom_index: u32) -> taffy::NodeId {
        let data = UiNodeData {
            dom_index,
            dirty: DirtyFlags::all(),
            size_revision: 0,
        };
        let node = self
            .inner
            .new_leaf_with_context(style, data)
            .expect("new_leaf_with_context should not fail");
        if self.root.is_none() {
            self.root = Some(node);
        }
        node
    }

    pub fn set_root(&mut self, node: taffy::NodeId) {
        self.root = Some(node);
    }

    pub fn add_child(&mut self, parent: taffy::NodeId, child: taffy::NodeId) {
        self.inner
            .add_child(parent, child)
            .expect("add_child should not fail");
    }

    /// Replace `parent`'s children with `children`, in that order.
    ///
    /// The order children are attached in is the order the layout algorithms
    /// lay them out in, so this is how a derived visual order reaches taffy.
    pub fn set_children(&mut self, parent: taffy::NodeId, children: &[taffy::NodeId]) {
        self.inner
            .set_children(parent, children)
            .expect("set_children should not fail");
    }

    /// Put `child` at `index` among `parent`'s children, moving the ones at or
    /// after it along.
    ///
    /// This is what a box that is not a document node needs: a derived box
    /// belongs at one end of its owner's children, and the owner's own
    /// children keep the order the document gave them. An index past the end
    /// appends.
    pub fn insert_child_at(&mut self, parent: taffy::NodeId, index: usize, child: taffy::NodeId) {
        let count = self.inner.child_count(parent);
        self.inner
            .insert_child_at_index(parent, index.min(count), child)
            .expect("insert_child_at_index should not fail");
    }

    /// Take `child` out of `parent`'s children, leaving the node itself alive.
    pub fn remove_child(&mut self, parent: taffy::NodeId, child: taffy::NodeId) {
        self.inner
            .remove_child(parent, child)
            .expect("remove_child should not fail");
    }

    pub fn remove_node(&mut self, node: taffy::NodeId) {
        if self.root == Some(node) {
            self.root = None;
        }
        self.rounded.remove(&node);
        self.changed.remove(&node);
        self.inner.remove(node).expect("remove should not fail");
    }

    pub fn set_style(&mut self, node: taffy::NodeId, style: taffy::Style) {
        self.inner
            .set_style(node, style)
            .expect("set_style should not fail");
    }

    pub fn mark_dirty(&mut self, node: taffy::NodeId, flags: DirtyFlags) {
        let data = self
            .inner
            .get_node_context_mut(node)
            .expect("node should exist");
        data.dirty |= flags;
    }

    pub fn clear_dirty(&mut self, node: taffy::NodeId) {
        let data = self
            .inner
            .get_node_context_mut(node)
            .expect("node should exist");
        data.dirty = DirtyFlags::empty();
    }

    pub fn is_dirty(&self, node: taffy::NodeId, flags: DirtyFlags) -> bool {
        let data = self
            .inner
            .get_node_context(node)
            .expect("node should exist");
        data.dirty.intersects(flags)
    }

    pub fn compute(&mut self, width: f32, height: f32) {
        self.compute_with_measure(width, height, |_, _, _, _, _| taffy::Size::ZERO);
    }

    /// Compute layout, sizing leaf nodes via `measure_fn`. The closure receives
    /// taffy's standard measure arguments (known dimensions, available space,
    /// node id, node context, style) and returns the leaf's size. Text leaves
    /// shape themselves at the candidate width through this hook; non-text
    /// leaves return `Size::ZERO`.
    ///
    /// The text crate provides the closure (acacia-ui-layout must not depend on
    /// it); the node context carried per leaf is [`UiNodeData`], so the closure
    /// can map a measured node back to its DOM index.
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
        if let Some(root) = self.root {
            self.inner
                .compute_layout_with_measure(
                    root,
                    taffy::Size {
                        width: taffy::AvailableSpace::Definite(width),
                        height: taffy::AvailableSpace::Definite(height),
                    },
                    // Since 0.14 the hook is handed the whole `LayoutInput` and
                    // owns producing the `LayoutOutput`. Running the measured
                    // size back through `compute_leaf_layout` is what taffy did
                    // internally for leaves up to 0.13, so the leaf still gets
                    // its style's size/min/max/padding/border applied on top of
                    // the measurement. The `calc` feature is off, so the
                    // resolver argument is never consulted.
                    |input, node, context, style| {
                        taffy::compute_leaf_layout(
                            input,
                            style,
                            |_, _| 0.0,
                            |known, available| measure_fn(known, available, node, context, style),
                        )
                    },
                )
                .expect("compute_layout should not fail");
            let mut resized = Vec::new();
            round_in_root_space(
                &self.inner,
                root,
                [0.0, 0.0],
                &mut self.rounded,
                &mut resized,
                &mut self.changed,
            );
            for node in resized {
                let data = self
                    .inner
                    .get_node_context_mut(node)
                    .expect("node should exist");
                data.size_revision = data
                    .size_revision
                    .checked_add(1)
                    .expect("layout size revision exhausted");
            }
        }
    }

    /// The children of `node`, in layout order.
    pub fn children(&self, node: taffy::NodeId) -> Vec<taffy::NodeId> {
        self.inner.children(node).unwrap_or_default()
    }

    pub fn layout(&self, node: taffy::NodeId) -> LayoutResult {
        let layout = self.final_layout(node);
        LayoutResult {
            x: layout.location.x,
            y: layout.location.y,
            width: layout.size.width,
            height: layout.size.height,
        }
    }

    /// The box a node lays its children out in: its border box less the
    /// border and padding the last layout gave it.
    ///
    /// This is what a container query measures, because it is the space a
    /// child is sized against — a padded box that fits a 400px child is not a
    /// 400px container.
    pub fn content_box(&self, node: taffy::NodeId) -> (f32, f32) {
        let layout = self.final_layout(node);
        let horizontal =
            layout.border.left + layout.border.right + layout.padding.left + layout.padding.right;
        let vertical =
            layout.border.top + layout.border.bottom + layout.padding.top + layout.padding.bottom;
        (
            (layout.size.width - horizontal).max(0.0),
            (layout.size.height - vertical).max(0.0),
        )
    }

    /// How far a node's content box sits inside its border box: the border and
    /// padding the last layout resolved on the leading edges.
    ///
    /// A node's children are positioned by taffy and already carry this. A box
    /// that holds content of its own instead of children -- a derived box and
    /// the text its `content` names -- is not, so it is what puts its own
    /// content inside its padding.
    pub fn content_origin(&self, node: taffy::NodeId) -> (f32, f32) {
        let layout = self.final_layout(node);
        (
            layout.border.left + layout.padding.left,
            layout.border.top + layout.padding.top,
        )
    }

    /// The box the last layout gave `node`, rounded; one the root has never
    /// reached keeps taffy's own, unrounded.
    fn final_layout(&self, node: taffy::NodeId) -> &taffy::Layout {
        match self.rounded.get(&node) {
            Some(layout) => layout,
            None => self.inner.layout(node).expect("node should exist"),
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
        self.inner
            .get_node_context(node)
            .expect("node should exist")
    }

    pub fn node_data_mut(&mut self, node: taffy::NodeId) -> &mut UiNodeData {
        self.inner
            .get_node_context_mut(node)
            .expect("node should exist")
    }
}

impl Default for LayoutTree {
    fn default() -> Self {
        Self::new()
    }
}

/// Rounds `node` and the boxes under it onto whole pixels of the root's space,
/// given where its parent's unrounded box starts in that space.
///
/// Each edge goes to the pixel nearest where it is in the root's space, so two
/// boxes that meet at one edge meet at one pixel, however far into a pixel
/// their parents start. A location stays relative to the parent, as the
/// difference of the two rounded corners, so adding them up along a chain
/// lands on the rounded corner itself. Border and padding round the same way
/// taffy rounds them.
fn round_in_root_space(
    tree: &taffy::TaffyTree<UiNodeData>,
    node: taffy::NodeId,
    parent: [f32; 2],
    rounded: &mut HashMap<taffy::NodeId, taffy::Layout>,
    resized: &mut Vec<taffy::NodeId>,
    changed: &mut HashSet<taffy::NodeId>,
) {
    let exact = *tree.unrounded_layout(node);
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
    let previous = rounded.insert(node, layout);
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
    for child in tree.child_ids(node) {
        round_in_root_space(tree, child, [x, y], rounded, resized, changed);
    }
}
