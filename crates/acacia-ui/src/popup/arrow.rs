//! The part of a popup that points at what it is anchored to.
//!
//! A tooltip's caret or a callout's tail is drawn by its author, inside the
//! popup, pointing at the anchor from where the popup's side and alignment put
//! it. When the layer then shifts the popup to keep it inside the viewport, a
//! tail left where it was drawn points past the anchor. An element written
//! `popup-arrow` is moved back along the edge it sits on by that shift, as far
//! as its parent's box reaches, so it keeps pointing where it did. Like a
//! placed popup's origin, the move is one answer the coordinate pass reads, so
//! drawing and hit-testing agree about it.

use acacia_ui_api::UiPopupSide;

use crate::mounted::{MountedDom, MountedUiInstance};

use super::PlacedPopup;

/// The attribute that marks the element a popup points at its anchor with.
const ARROW: &str = "popup-arrow";

impl MountedUiInstance {
    /// The arrow inside `popup`, and how far it moves from where its parent
    /// laid it out for the popup to point from `placed`. `None` for a popup
    /// with no arrow.
    pub(super) fn arrow_nudge(&self, popup: u32, placed: PlacedPopup) -> Option<(u32, [f32; 2])> {
        let view = self.view();
        let arrow = find(view, popup)?;
        let own = self.laid_out(arrow)?;
        let room = self.laid_out(view.parent(arrow)?)?;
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
        // Layout rounds a box that falls on a half pixel up, as the popup's
        // own origin was, so a half left over is rounded down to undo one.
        let at = ((start - placed.slide[axis]).min(limit - extent).max(0.0) - 0.5).ceil();
        let mut nudge = [0.0; 2];
        nudge[axis] = at - start;
        Some((arrow, nudge))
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
