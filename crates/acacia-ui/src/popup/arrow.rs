//! The part of a popup that points at what it is anchored to.
//!
//! A tooltip's caret or a callout's tail is drawn by its author, inside the
//! popup. An element written `popup-arrow` slides along its parent's edge to
//! point at the anchor's centre, regardless of alignment or viewport shifts.
//! Its base stays between the rounded corners of that edge. Like a
//! placed popup's origin, the move is one answer the coordinate pass reads, so
//! drawing and hit-testing agree about it.

use acacia_ui_api::UiPopupSide;
use acacia_ui_style::LengthPercentage;

use crate::mounted::{MountedDom, MountedUiInstance};

use super::PlacedPopup;

/// The attribute that marks the element a popup points at its anchor with.
const ARROW: &str = "popup-arrow";

impl MountedUiInstance {
    /// The arrow inside `popup`, and how far it moves from where its parent
    /// laid it out for the popup to point from `placed`. `None` for a popup
    /// with no arrow.
    pub(super) fn arrow_nudge(
        &self,
        popup: u32,
        placed: PlacedPopup,
        anchor: [f32; 4],
    ) -> Option<(u32, [f32; 2])> {
        let view = self.view();
        let arrow = find(view, popup)?;
        let own = self.laid_out(arrow)?;
        let parent = view.parent(arrow)?;
        let room = self.laid_out(parent)?;
        let origin = self.origin_in_popup(parent, popup)?;
        // The arrow slides along the edge it hangs past. One drawn inside its
        // parent sits on the edge that faces the anchor, which runs across the
        // side the popup opened on.
        let past_top_or_bottom = own.y + own.height <= 0.0 || own.y >= room.height;
        let past_left_or_right = own.x + own.width <= 0.0 || own.x >= room.width;
        let along_x = past_top_or_bottom
            || (!past_left_or_right
                && matches!(placed.side, UiPopupSide::Top | UiPopupSide::Bottom));
        let (axis, start, extent, limit) = if along_x {
            (0, own.x, own.width, room.width)
        } else {
            (1, own.y, own.height, room.height)
        };
        let radii = &view.style(parent).border_radius;
        let resolve = |radius: LengthPercentage| match radius {
            LengthPercentage::Px(px) => px,
            LengthPercentage::Percent(percent) => room.width * percent / 100.0,
        };
        let radii = acacia_ui_paint::clip::constrain_corner_radii(
            [
                radii.top_left,
                radii.top_right,
                radii.bottom_right,
                radii.bottom_left,
            ]
            .map(|radius| [resolve(radius); 2]),
            room.width,
            room.height,
        )
        .map(|radius| radius[0].min(room.width.min(room.height) * 0.5));
        let (low, high) = if along_x {
            if own.y + own.height * 0.5 < room.height * 0.5 {
                (radii[0], radii[1])
            } else {
                (radii[3], radii[2])
            }
        } else if own.x + own.width * 0.5 < room.width * 0.5 {
            (radii[0], radii[3])
        } else {
            (radii[1], radii[2])
        };
        let available = (limit - extent).max(0.0);
        let (low, high) = if low + high <= available {
            (low, available - high)
        } else {
            (available * 0.5, available * 0.5)
        };
        let aim = anchor[axis] + anchor[axis + 2] * 0.5;
        let wanted = aim - placed.origin[axis] - origin[axis] - extent * 0.5;
        let at = (wanted - 0.5).ceil().clamp(low, high);
        let mut nudge = [0.0; 2];
        nudge[axis] = at - start;
        Some((arrow, nudge))
    }

    /// The arrow parent's origin relative to the popup's final origin. Read
    /// layout rather than the previous frame's popup/arrow projection.
    fn origin_in_popup(&self, mut node: u32, popup: u32) -> Option<[f32; 2]> {
        let mut origin = [0.0; 2];
        while node != popup {
            let layout = self.laid_out(node)?;
            node = self.view().parent(node)?;
            origin[0] += layout.x - self.nodes[node as usize].scroll_offset[0];
            origin[1] += layout.y - self.nodes[node as usize].scroll_offset[1];
        }
        Some(origin)
    }
}

/// The first element inside `popup`, in document order, written `popup-arrow`.
fn find(view: MountedDom<'_>, popup: u32) -> Option<u32> {
    let mut stack: Vec<u32> = view.children(popup).iter().rev().copied().collect();
    while let Some(node) = stack.pop() {
        if view.value(node, ARROW).is_some() {
            return Some(node);
        }
        stack.extend(view.children(node).iter().rev());
    }
    None
}
