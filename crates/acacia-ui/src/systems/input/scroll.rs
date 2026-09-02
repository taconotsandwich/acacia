use super::*;

/// Walk from `start` up through ancestors to find the nearest node with
/// `overflow: scroll`.
pub(super) fn find_scrollable_ancestor(state: &UICanvasState, start: u32) -> Option<u32> {
    let mut current = Some(start);
    while let Some(idx) = current {
        if state.dom.nodes[idx as usize].computed_style.overflow == Overflow::Scroll {
            return Some(idx);
        }
        current = state.dom.nodes[idx as usize].parent;
    }
    None
}

/// Apply scroll delta to a scrollable node, clamping within content bounds.
pub(super) fn apply_scroll(state: &mut UICanvasState, node_idx: u32, delta: [f32; 2]) {
    let node = &state.dom.nodes[node_idx as usize];
    let Some(layout) = state.inline_layout.node_box(node_idx).or_else(|| {
        node.taffy_node
            .map(|taffy_id| state.layout_tree.layout(taffy_id))
    }) else {
        return;
    };
    let container_w = layout.width;
    let container_h = layout.height;

    // Sum up children content size to determine scroll bounds
    let mut content_w: f32 = 0.0;
    let mut content_h: f32 = 0.0;
    for &child_idx in &node.children {
        let child = &state.dom.nodes[child_idx as usize];
        if let Some(child_layout) = state.inline_layout.node_box(child_idx).or_else(|| {
            child
                .taffy_node
                .map(|taffy_id| state.layout_tree.layout(taffy_id))
        }) {
            let right = child_layout.x + child_layout.width;
            let bottom = child_layout.y + child_layout.height;
            content_w = content_w.max(right);
            content_h = content_h.max(bottom);
        }
    }

    let max_scroll_x = (content_w - container_w).max(0.0);
    let max_scroll_y = (content_h - container_h).max(0.0);

    let scroll_speed = 20.0;
    let old_offset = state.dom.nodes[node_idx as usize].scroll_offset;
    let new_offset = [
        (old_offset[0] + delta[0] * scroll_speed).clamp(0.0, max_scroll_x),
        (old_offset[1] + delta[1] * scroll_speed).clamp(0.0, max_scroll_y),
    ];
    if new_offset == old_offset {
        return;
    }
    state.dom.nodes[node_idx as usize].scroll_offset = new_offset;

    // Cached geometry is stored in canvas coordinates. Scrolling moves the
    // descendants without changing layout, so repaint exactly this subtree.
    let mut stack = vec![node_idx];
    while let Some(idx) = stack.pop() {
        let node = &mut state.dom.nodes[idx as usize];
        node.dirty.insert(DirtyFlags::PAINT_DIRTY);
        stack.extend_from_slice(&node.children);
    }
}
