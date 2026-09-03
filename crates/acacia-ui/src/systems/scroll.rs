//! The one place a scroll offset comes from.
//!
//! A box that scrolls holds a viewport, a content extent and an offset within
//! the two. Nothing derives those three anywhere else: a wheel, a pan, a
//! scrollbar and a scroll into view all state a movement and read the answer
//! back from here, so a control has no scroll policy of its own to disagree
//! with.
//!
//! The viewport is the rectangle the box confines its descendants to, which is
//! its border box -- the same rectangle overflow clips to, so what can be
//! scrolled to is exactly what can be seen. The content extent is how far the
//! descendants reach inside it, measured in the unscrolled coordinate space
//! layout put them in, and gathered through every descendant that does not cut
//! its own overflow off. The offset never leaves `0..=content - viewport`.
//!
//! A movement is stated in logical pixels. A wheel reports lines, so it is
//! normalized by [`LINE`] first; a pan reports the pixels the contact
//! travelled, and dragging the content one way scrolls it the other. Whichever
//! it was, the movement is routed to the nearest box holding the pointer that
//! scrolls the axis and still has room along it. `overscroll-behavior` decides
//! whether a box the movement has exhausted lets it carry on to the box above.

use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{OverflowAxes, Overscroll};

use crate::mounted::MountedUiInstance;

/// How far one wheel line carries.
///
/// A wheel reports lines and a pan reports pixels, so a wheel is turned into
/// pixels here and the two are the same movement afterwards.
pub(crate) const LINE: f32 = 20.0;

/// The two axes, in the order every `[f32; 2]` here is written in.
const AXES: [usize; 2] = [0, 1];

/// The space one box scrolls through, in the coordinates layout gave its
/// children.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScrollArea {
    /// The rectangle the box shows its content through.
    pub(crate) viewport: [f32; 2],
    /// How far the content reaches from the viewport's own origin.
    pub(crate) content: [f32; 2],
    /// Where the content sits under the viewport now.
    pub(crate) offset: [f32; 2],
    /// What the box does with what overflows it, which is what decides whether
    /// an axis has any room at all.
    pub(crate) axes: OverflowAxes,
}

impl ScrollArea {
    /// The furthest offset each axis may take. An axis that does not scroll
    /// has no room whatever its content reaches.
    pub(crate) fn limit(&self) -> [f32; 2] {
        let scrolls = [self.axes.x.scrolls(), self.axes.y.scrolls()];
        AXES.map(|axis| {
            if scrolls[axis] {
                (self.content[axis] - self.viewport[axis]).max(0.0)
            } else {
                0.0
            }
        })
    }

    /// The offset `wanted` becomes once the box's own room is applied.
    pub(crate) fn clamped(&self, wanted: [f32; 2]) -> [f32; 2] {
        let limit = self.limit();
        AXES.map(|axis| wanted[axis].clamp(0.0, limit[axis]))
    }

    /// Whether the box can still move along `axis` in the direction `delta`
    /// asks for.
    fn room(&self, axis: usize, delta: f32) -> bool {
        let limit = self.limit()[axis];
        (delta > 0.0 && self.offset[axis] < limit) || (delta < 0.0 && self.offset[axis] > 0.0)
    }
}

/// What one box says about the space it scrolls through, or `None` when it has
/// no layout to say it with.
pub(crate) fn area(state: &MountedUiInstance, node: u32) -> Option<ScrollArea> {
    let viewport = box_of(state, node)?;
    Some(ScrollArea {
        viewport: [viewport[2], viewport[3]],
        content: content_extent(state, node, [viewport[2], viewport[3]]),
        offset: state.nodes[node as usize].scroll_offset,
        axes: state.nodes[node as usize].computed_style.overflow(),
    })
}

/// Put `node` at `offset`, within the room it has, and report whether it moved.
pub(crate) fn scroll_to(state: &mut MountedUiInstance, node: u32, offset: [f32; 2]) -> bool {
    let Some(area) = area(state, node) else {
        return false;
    };
    let wanted = area.clamped(offset);
    if wanted == area.offset {
        return false;
    }
    state.nodes[node as usize].scroll_offset = wanted;
    // Cached geometry is stored in canvas coordinates. Scrolling moves the
    // descendants without changing layout, so repaint exactly this subtree.
    let mut stack = vec![node];
    while let Some(idx) = stack.pop() {
        state.nodes[idx as usize]
            .dirty
            .insert(DirtyFlags::PAINT_DIRTY);
        stack.extend_from_slice(state.view().children(idx));
    }
    true
}

/// Move the box a wheel over `from` turns, and report what moved by how much.
///
/// The delta is in lines, which is what a wheel reports.
pub(crate) fn wheel(
    state: &mut MountedUiInstance,
    from: u32,
    lines: [f32; 2],
) -> Vec<(u32, [f32; 2])> {
    carry(state, from, [lines[0] * LINE, lines[1] * LINE])
}

/// Move the box a pan over `from` drags, and report what moved by how much.
///
/// The delta is the pixels the contact travelled. Dragging the content down
/// brings what is above it into view, so the offset moves against the drag.
pub(crate) fn pan(
    state: &mut MountedUiInstance,
    from: u32,
    travel: [f32; 2],
) -> Vec<(u32, [f32; 2])> {
    carry(state, from, [-travel[0], -travel[1]])
}

/// Route a pixel movement out of `from` and apply it, axis by axis.
///
/// The two axes are routed apart, because a box that scrolls one of them takes
/// only that one, so a movement can land on two boxes at once. What each box
/// took is reported once, whichever axes it took.
fn carry(state: &mut MountedUiInstance, from: u32, delta: [f32; 2]) -> Vec<(u32, [f32; 2])> {
    let mut taken: Vec<(u32, [f32; 2])> = Vec::new();
    for axis in AXES {
        if delta[axis] == 0.0 {
            continue;
        }
        let Some(node) = eligible(state, from, axis, delta[axis]) else {
            continue;
        };
        match taken.iter_mut().find(|(idx, _)| *idx == node) {
            Some((_, moved)) => moved[axis] = delta[axis],
            None => {
                let mut moved = [0.0, 0.0];
                moved[axis] = delta[axis];
                taken.push((node, moved));
            }
        }
    }
    taken.retain(|&(node, moved)| {
        let offset = state.nodes[node as usize].scroll_offset;
        scroll_to(state, node, [offset[0] + moved[0], offset[1] + moved[1]])
    });
    taken
}

/// The nearest box holding `from` -- `from` itself included -- that scrolls
/// `axis` and still has room along it in the direction `delta` asks for.
///
/// A box that scrolls the axis but has run out of room passes the movement on
/// only while its `overscroll-behavior` chains; `contain` and `none` end the
/// walk there, so the movement reaches nothing rather than the page behind.
fn eligible(state: &MountedUiInstance, from: u32, axis: usize, delta: f32) -> Option<u32> {
    let mut current = Some(from);
    while let Some(node) = current {
        let overflow = state.nodes[node as usize].computed_style.overflow();
        let scrolls = [overflow.x.scrolls(), overflow.y.scrolls()];
        if scrolls[axis] {
            if area(state, node).is_some_and(|area| area.room(axis, delta)) {
                return Some(node);
            }
            if !behavior(state, node, axis).chains() {
                return None;
            }
        }
        current = state.view().parent(node);
    }
    None
}

/// What `node` does with a movement along `axis` it has no more room for.
fn behavior(state: &MountedUiInstance, node: u32, axis: usize) -> Overscroll {
    let style = &state.nodes[node as usize].computed_style;
    match axis {
        0 => style.overscroll_behavior_x,
        _ => style.overscroll_behavior_y,
    }
}

/// The box layout gave `node`, as `[x, y, width, height]` in its parent's
/// child coordinates.
fn box_of(state: &MountedUiInstance, node: u32) -> Option<[f32; 4]> {
    let layout = state.inline_layout.node_box(node).or_else(|| {
        state.nodes[node as usize]
            .taffy_node
            .map(|taffy| state.layout_tree.layout(taffy))
    })?;
    Some([layout.x, layout.y, layout.width, layout.height])
}

/// How far `node`'s content reaches from its own origin.
///
/// Every descendant counts along an axis until one of them cuts that axis off:
/// what a box clips is the box's own to scroll to, so the walk stops there and
/// takes only its border box. The extent never reports less than the viewport,
/// because content that fits leaves nothing to scroll to.
fn content_extent(state: &MountedUiInstance, node: u32, viewport: [f32; 2]) -> [f32; 2] {
    let mut extent = viewport;
    let mut stack: Vec<(u32, [f32; 2], [bool; 2])> = vec![(node, [0.0, 0.0], [true, true])];
    while let Some((parent, origin, open)) = stack.pop() {
        for &child in state.view().children(parent) {
            let Some(child_box) = box_of(state, child) else {
                continue;
            };
            let corner = [origin[0] + child_box[0], origin[1] + child_box[1]];
            for axis in AXES {
                if open[axis] {
                    extent[axis] = extent[axis].max(corner[axis] + child_box[2 + axis]);
                }
            }
            let cuts = state.nodes[child as usize].computed_style.overflow();
            let deeper = [open[0] && !cuts.x.clips(), open[1] && !cuts.y.clips()];
            if deeper[0] || deeper[1] {
                stack.push((child, corner, deeper));
            }
        }
    }
    extent
}
