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
use acacia_ui_api::{UICommandError, UIElementId, UIElementRect, UIExtent, UIOptionElementId, UIPresentationHit};

use acacia_window::WindowId;

use super::element_of;
use crate::MountedUIInstance;
use crate::mounted::UIDocumentStore;
use crate::systems::node_window_rect;
use crate::systems::window_hit::{UICanvasTarget, hit_test_window, window_canvases};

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
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<UIElementRect, UICommandError> {
    let node = element_of(world, state, element)?;
    let [x, y, width, height] = node_window_rect(world, state, node).ok_or(UICommandError::WrongValueKind)?;
    let (Some(width), Some(height)) = (UIExtent::new(width), UIExtent::new(height)) else {
        return Err(UICommandError::WrongValueKind);
    };
    if !x.is_finite() || !y.is_finite() {
        return Err(UICommandError::WrongValueKind);
    }
    Ok(UIElementRect {
        window: state.target_window.0,
        x,
        y,
        width,
        height,
    })
}

/// What a press at a point on a window lands on, with the point in both spaces.
///
/// The point lands where input would land it, among the canvases of `store`
/// the window holds: past mounted canvases and the host boxes, scrollbars and
/// popups drawn over them, and nowhere a modal popup keeps out of reach. A
/// scrollbar names the box it scrolls. A point that hits nothing is an answer,
/// not a refusal: the record carries no element and repeats the point it was
/// asked about. The local coordinates are measured from the hit element's own
/// box, in the same logical window units, so a consumer can offset a drag by
/// them without converting anything. `None` when the window holds no canvas.
pub fn presentation_hit_test_window(
    world: &World,
    store: &UIDocumentStore,
    window: WindowId,
    window_position: [f32; 2],
) -> Option<UIPresentationHit> {
    window_canvases(store, window)?;
    let [window_x, window_y] = window_position;
    let hit = hit_test_window(world, store, window, window_position).and_then(|hit| {
        let node = match hit.target {
            UICanvasTarget::Element(node) => node,
            UICanvasTarget::Scrollbar(bar) => bar.node,
        };
        Some((store.get(hit.canvas)?, node))
    });
    // Nothing hit means no box to measure from, so the local point is the
    // origin rather than the window point restated under another name.
    let [local_x, local_y] = hit
        .and_then(|(state, node)| node_window_rect(world, state, node))
        .map_or([0.0, 0.0], |rect| [window_x - rect[0], window_y - rect[1]]);
    Some(UIPresentationHit {
        window: window.0,
        element: hit.map_or_else(UIOptionElementId::none, |(state, node)| {
            UIOptionElementId::some(state.identify(node))
        }),
        window_x,
        window_y,
        local_x,
        local_y,
    })
}
