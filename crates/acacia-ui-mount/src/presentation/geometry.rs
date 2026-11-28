//! Where a mounted element is, and what is under a point.
//!
//! Both answers are in logical window coordinates: the units a window reports a
//! click in, before the display's scale factor turns them into physical pixels.
//! A canvas is drawn somewhere on its window at some scale, and a document is
//! laid out in its own space; the mapping between the two is the one the
//! pointer path already uses, read in the other direction, so a rectangle this
//! surface reports and a click a consumer receives are in the same space.
//!
//! A canvas drawn in the world is not a rectangle on any window. It answers
//! neither question, which is what the pointer path answers about it too.

use acacia_ecs::World;
use acacia_ui_api::{
    UiCommandError, UiElementId, UiElementRect, UiExtent, UiHitTestResult, UiOptionElementId,
};

use super::element_of;
use crate::MountedUiInstance;
use crate::systems::{hit_test_canvas_from_window, node_window_rect};

/// The box an element occupies on its window, in logical window coordinates.
///
/// An element nothing draws reports the empty box the layout gives it, which is
/// what asking a hidden element where it is has always answered; whether it is
/// shown is its own facet and is asked for as one. An element in a document no
/// pass has laid out yet, and a text run, which is part of the element that
/// holds it rather than a box of its own, are placed nowhere at all and are
/// refused.
pub fn presentation_element_rect(
    world: &World,
    state: &MountedUiInstance,
    element: UiElementId,
) -> Result<UiElementRect, UiCommandError> {
    let node = element_of(state, element)?;
    let [x, y, width, height] =
        node_window_rect(world, state, node).ok_or(UiCommandError::WrongValueKind)?;
    let (Some(width), Some(height)) = (UiExtent::new(width), UiExtent::new(height)) else {
        return Err(UiCommandError::WrongValueKind);
    };
    if !x.is_finite() || !y.is_finite() {
        return Err(UiCommandError::WrongValueKind);
    }
    Ok(UiElementRect {
        window: state.target_window.0,
        x,
        y,
        width,
        height,
    })
}

/// The element under a point on the window, with the point in both spaces.
///
/// A point that hits nothing is an answer, not a refusal: the record carries no
/// element and repeats the point it was asked about. The local coordinates are
/// measured from the hit element's own box, in the same logical window units,
/// so a consumer can offset a drag by them without converting anything.
pub fn presentation_hit_test(
    world: &World,
    state: &MountedUiInstance,
    window_position: [f32; 2],
) -> UiHitTestResult {
    let [window_x, window_y] = window_position;
    let hit = (window_x.is_finite() && window_y.is_finite())
        .then(|| hit_test_canvas_from_window(world, state, window_position))
        .flatten();
    // Nothing hit means no box to measure from, so the local point is the
    // origin rather than the window point restated under another name.
    let [local_x, local_y] = hit
        .and_then(|node| node_window_rect(world, state, node))
        .map_or([0.0, 0.0], |rect| [window_x - rect[0], window_y - rect[1]]);
    UiHitTestResult {
        window: state.target_window.0,
        element: hit.map_or_else(UiOptionElementId::none, |node| {
            UiOptionElementId::some(state.identify(node))
        }),
        window_x,
        window_y,
        local_x,
        local_y,
    }
}
