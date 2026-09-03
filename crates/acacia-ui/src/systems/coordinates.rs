use acacia_ui_layout::{LayoutResult, LayoutTree};

use crate::canvas_state::InlineLayoutState;
use crate::mounted::MountedDom;

/// Canvas-space geometry for one laid-out DOM node.
///
/// A node's own border box is positioned in its parent's child-content space.
/// Its scroll offset applies only to the coordinate space handed to children,
/// so the node and its overflow clip remain stationary while descendants move.
#[derive(Clone, Copy, Debug)]
pub(super) struct NodeCoordinates {
    pub(super) border_box: LayoutResult,
    pub(super) child_origin: [f32; 2],
}

pub(super) fn node_coordinates(
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    idx: u32,
    parent_child_origin: [f32; 2],
) -> Option<NodeCoordinates> {
    let node = &view.nodes[idx as usize];
    let layout = inline_layout
        .node_box(idx)
        .or_else(|| node.taffy_node.map(|node| layout_tree.layout(node)))?;
    let border_box = LayoutResult {
        x: parent_child_origin[0] + layout.x,
        y: parent_child_origin[1] + layout.y,
        width: layout.width,
        height: layout.height,
    };
    Some(NodeCoordinates {
        child_origin: [
            border_box.x - node.scroll_offset[0],
            border_box.y - node.scroll_offset[1],
        ],
        border_box,
    })
}

pub(crate) fn absolute_layout_rect(
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    inline_layout: &InlineLayoutState,
    idx: u32,
) -> Option<LayoutResult> {
    if idx as usize >= view.len() {
        return None;
    }
    let mut chain = Vec::new();
    let mut current = Some(idx);
    while let Some(node_idx) = current {
        chain.push(node_idx);
        current = view.parent(node_idx);
    }

    let mut parent_child_origin = [0.0, 0.0];
    let mut result = None;
    for node_idx in chain.into_iter().rev() {
        let coordinates = node_coordinates(
            view,
            layout_tree,
            inline_layout,
            node_idx,
            parent_child_origin,
        )?;
        parent_child_origin = coordinates.child_origin;
        result = Some(coordinates.border_box);
    }
    result
}
