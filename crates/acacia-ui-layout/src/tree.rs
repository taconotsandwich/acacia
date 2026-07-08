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
}

#[derive(Debug, thiserror::Error)]
pub enum LayoutError {
    #[error("taffy error: {0}")]
    Taffy(#[from] taffy::TaffyError),
}

pub struct LayoutTree {
    inner: taffy::TaffyTree<UiNodeData>,
    root: Option<taffy::NodeId>,
}

impl LayoutTree {
    pub fn new() -> Self {
        Self {
            inner: taffy::TaffyTree::new(),
            root: None,
        }
    }

    pub fn add_node(&mut self, style: taffy::Style, dom_index: u32) -> taffy::NodeId {
        let data = UiNodeData {
            dom_index,
            dirty: DirtyFlags::all(),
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

    pub fn remove_node(&mut self, node: taffy::NodeId) {
        if self.root == Some(node) {
            self.root = None;
        }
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
    pub fn compute_with_measure<F>(&mut self, width: f32, height: f32, measure_fn: F)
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
                    measure_fn,
                )
                .expect("compute_layout should not fail");
        }
    }

    pub fn layout(&self, node: taffy::NodeId) -> LayoutResult {
        let layout = self.inner.layout(node).expect("node should exist");
        LayoutResult {
            x: layout.location.x,
            y: layout.location.y,
            width: layout.size.width,
            height: layout.size.height,
        }
    }

    pub fn root(&self) -> Option<taffy::NodeId> {
        self.root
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
