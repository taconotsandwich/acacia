//! Keeping what is on screen where it is when the layout moves under it.
//!
//! A box that has scrolled shows one band of its content. When something above
//! that band changes size -- an image arrives, a line reflows, a row is
//! inserted -- everything after it moves by that difference, and the band the
//! viewer was reading slides away under an offset that never changed. An
//! anchor is one descendant measured before the layout runs and put back
//! afterwards, so the offset is whatever keeps that descendant where it was:
//! the same content on screen rather than the same number in the offset.
//!
//! The anchor is taken from the layout the pass starts with, so it names what
//! was on screen when the pass began, and it is put back against the layout the
//! pass produced. It lives no longer than that: nothing adds or removes a node
//! inside one pass, so the descendant it names is still that descendant, and
//! the next pass measures the screen again rather than trusting a number from
//! an older one.
//!
//! A box resting at its start edge anchors nothing. There is nothing above the
//! band to push it, and holding its first row still is exactly what would stop
//! a list from growing into its own top.
//!
//! None of this publishes anything. An offset that changes to keep the content
//! still moved nothing anyone can see, and reporting it would tell a consumer
//! the view scrolled when it visibly did not.

use crate::mounted::MountedUiInstance;

use super::{AXES, ScrollArea, area, rect_within};

/// One box's hold on the content it is showing.
#[derive(Clone, Debug)]
pub(crate) struct ScrollAnchor {
    /// The box that is scrolling.
    container: u32,
    /// The descendant it is holding still.
    node: u32,
    container_id: acacia_ui_api::UiElementId,
    node_id: acacia_ui_api::UiElementId,
    /// Where that descendant sat in the box's content when the anchor was
    /// taken.
    position: [f32; 2],
}

/// What every box that has scrolled is holding on to, measured against the
/// layout that is about to be replaced.
pub(crate) fn capture(state: &MountedUiInstance) -> Vec<ScrollAnchor> {
    let view = state.scroll_view();
    let mut anchors = Vec::new();
    for node in 0..state.node_count() as u32 {
        if state.nodes[node as usize].virtual_extent.is_some() {
            continue;
        }
        let overflow = view.dom.style(node).overflow();
        if !overflow.x.scrolls() && !overflow.y.scrolls() {
            continue;
        }
        let Some(area) = area(view, node) else {
            continue;
        };
        if area.offset == [0.0, 0.0] {
            continue;
        }
        anchors.extend(choose(state, node, &area));
    }
    anchors
}

/// Put each anchored box back where its anchor is now.
pub(crate) fn restore(state: &mut MountedUiInstance, anchors: &[ScrollAnchor]) {
    let mut moved: Vec<(u32, [f32; 2])> = Vec::new();
    {
        let view = state.scroll_view();
        for anchor in anchors {
            if state.resolve(anchor.container_id).is_err() || state.resolve(anchor.node_id).is_err()
            {
                continue;
            }
            let (Some(rect), Some(area)) = (
                rect_within(view, anchor.container, anchor.node),
                area(view, anchor.container),
            ) else {
                continue;
            };
            let wanted = area
                .clamped(AXES.map(|axis| area.offset[axis] + rect[axis] - anchor.position[axis]));
            if wanted != area.offset {
                moved.push((anchor.container, wanted));
            }
        }
    }
    for (node, offset) in moved {
        state.nodes[node as usize].scroll_offset = offset;
        state.placements.invalidate(node);
    }
}

/// The descendant `container` is holding still: the first one in document
/// order that the box is actually showing.
///
/// The walk stops at a box that cuts its own overflow off, because what such a
/// box shows is its own to decide and moves with its own offset rather than
/// this one's.
fn choose(state: &MountedUiInstance, container: u32, area: &ScrollArea) -> Option<ScrollAnchor> {
    let view = state.scroll_view();
    let start = area.offset[1];
    let end = start + area.viewport[1];
    let mut stack: Vec<u32> = view.dom.children(container).iter().rev().copied().collect();
    while let Some(node) = stack.pop() {
        let Some(rect) = rect_within(view, container, node) else {
            continue;
        };
        if rect[1] + rect[3] > start && rect[1] < end {
            return Some(ScrollAnchor {
                container,
                node,
                container_id: state.identify(container),
                node_id: state.identify(node),
                position: [rect[0], rect[1]],
            });
        }
        let cuts = view.dom.style(node).overflow();
        if !cuts.x.clips() && !cuts.y.clips() {
            stack.extend(view.dom.children(node).iter().rev().copied());
        }
    }
    None
}
