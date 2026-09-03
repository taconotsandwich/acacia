use super::*;

/// Walk from `start` up through ancestors to find the nearest box that scrolls
/// along an axis this wheel actually moves.
///
/// A box that scrolls one axis only takes the wheel for that axis, so a
/// horizontal wheel over a horizontally scrolling child reaches the child
/// while a vertical one passes it by to whatever scrolls vertically.
pub(super) fn find_scrollable_ancestor(
    state: &MountedUiInstance,
    start: u32,
    delta: [f32; 2],
) -> Option<u32> {
    let mut current = Some(start);
    while let Some(idx) = current {
        let overflow = state.nodes[idx as usize].computed_style.overflow();
        if (delta[0] != 0.0 && overflow.x.scrolls()) || (delta[1] != 0.0 && overflow.y.scrolls()) {
            return Some(idx);
        }
        current = state.dom().nodes[idx as usize].parent;
    }
    None
}

/// How far a box can be scrolled along each axis, in logical units.
///
/// An axis that does not scroll has no extent to scroll through, so a box the
/// author did not let scroll reports zero however far its children overflow it.
/// This is the one definition of the bound: the wheel clamps against it and the
/// published snapshot reports it, so what a consumer reads and what a scroll
/// obeys can never disagree.
pub(crate) fn scroll_extent(state: &MountedUiInstance, node_idx: u32) -> [f32; 2] {
    let Some(layout) = state.inline_layout.node_box(node_idx).or_else(|| {
        state.nodes[node_idx as usize]
            .taffy_node
            .map(|taffy_id| state.layout_tree.layout(taffy_id))
    }) else {
        return [0.0, 0.0];
    };

    // Sum up children content size to determine scroll bounds
    let mut content_w: f32 = 0.0;
    let mut content_h: f32 = 0.0;
    for &child_idx in &state.dom().nodes[node_idx as usize].children {
        if let Some(child_layout) = state.inline_layout.node_box(child_idx).or_else(|| {
            state.nodes[child_idx as usize]
                .taffy_node
                .map(|taffy_id| state.layout_tree.layout(taffy_id))
        }) {
            let right = child_layout.x + child_layout.width;
            let bottom = child_layout.y + child_layout.height;
            content_w = content_w.max(right);
            content_h = content_h.max(bottom);
        }
    }

    let overflow = state.nodes[node_idx as usize].computed_style.overflow();
    [
        if overflow.x.scrolls() {
            (content_w - layout.width).max(0.0)
        } else {
            0.0
        },
        if overflow.y.scrolls() {
            (content_h - layout.height).max(0.0)
        } else {
            0.0
        },
    ]
}

/// Apply scroll delta to a scrollable node, clamping within content bounds.
pub(super) fn apply_scroll(state: &mut MountedUiInstance, node_idx: u32, delta: [f32; 2]) {
    let [max_scroll_x, max_scroll_y] = scroll_extent(state, node_idx);

    let scroll_speed = 20.0;
    let old_offset = state.nodes[node_idx as usize].scroll_offset;
    let new_offset = [
        (old_offset[0] + delta[0] * scroll_speed).clamp(0.0, max_scroll_x),
        (old_offset[1] + delta[1] * scroll_speed).clamp(0.0, max_scroll_y),
    ];
    if new_offset == old_offset {
        return;
    }
    state.nodes[node_idx as usize].scroll_offset = new_offset;

    // Cached geometry is stored in canvas coordinates. Scrolling moves the
    // descendants without changing layout, so repaint exactly this subtree.
    let mut stack = vec![node_idx];
    while let Some(idx) = stack.pop() {
        state.nodes[idx as usize]
            .dirty
            .insert(DirtyFlags::PAINT_DIRTY);
        stack.extend_from_slice(&state.document.dom.nodes[idx as usize].children);
    }
}
