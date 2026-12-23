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

use std::collections::HashMap;

use acacia_core::{Entity, Rect};
use acacia_ecs::World;
use acacia_events::entity_to_u64;
use acacia_ui_api::{DomRect, UICommandError, UIDocumentInstanceId, UIElementRect, UIExtent, UIPresentationHit};

use acacia_window::WindowId;

use super::element_of;
use crate::MountedUIInstance;
use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::UIDocumentStore;
use crate::systems::coordinates::for_each_layout_rect;
use crate::systems::window_hit::{UICanvasTarget, hit_test_window, window_canvases};
use crate::systems::{canvas_window_frame, node_window_rect, window_rect};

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
    element: Entity,
) -> Result<UIElementRect, UICommandError> {
    let node = element_of(world, state, element)?;
    node_window_rect(world, state, node)
        .and_then(|rect| element_rect(state, rect))
        .ok_or(UICommandError::WrongValueKind)
}

/// `rect` as the box of an element of `state`, or `None` for one no layout
/// can have placed.
fn element_rect(state: &MountedUIInstance, [x, y, width, height]: [f32; 4]) -> Option<UIElementRect> {
    let (width, height) = (UIExtent::new(width)?, UIExtent::new(height)?);
    (x.is_finite() && y.is_finite()).then_some(UIElementRect {
        window: state.target_window.0,
        x,
        y,
        width,
        height,
    })
}

/// `rect` as the DOM names it.
pub(crate) fn dom_rect(rect: UIElementRect) -> DomRect {
    DomRect {
        x: rect.x,
        y: rect.y,
        width: rect.width.get(),
        height: rect.height.get(),
    }
}

/// How far `node` has scrolled what it holds, in logical pixels.
pub(crate) fn node_scroll_offset(view: UITreeView<'_, '_>, node: Entity) -> [f32; 2] {
    view.scroll_offset(node)
        .map(|offset| if offset.is_finite() { offset } else { 0.0 })
}

/// Where one node of a mounted document is on its window, and how far it has
/// scrolled what it holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIElementPlacement {
    /// The box [`presentation_element_rect`] answers, or `None` for a node it
    /// refuses because it is placed nowhere.
    pub rect: Option<DomRect>,
    /// The scroll offset in logical pixels.
    pub scroll_offset: [f32; 2],
}

/// What [`presentation_placements`] of one canvas follow: while two marks are
/// equal, every placement is what it was.
///
/// Every change to a box, a transform or the tree is damage the semantics
/// pass derives the document again for, so its revision covers them all. The
/// count of moved boxes also covers a scroll before that pass has run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIPlacementMark {
    instance: UIDocumentInstanceId,
    generation: u32,
    revision: u64,
    box_moves: u64,
    frame: Option<([f32; 4], (f32, f32))>,
}

/// The mark the placements of `state` have now, read without visiting a node.
pub fn presentation_placement_mark(world: &World, state: &MountedUIInstance) -> UIPlacementMark {
    UIPlacementMark {
        instance: state.document_instance(),
        generation: state.generation(),
        revision: state.presentation_revision,
        box_moves: state.placements.box_moves(),
        frame: canvas_window_frame(world, state),
    }
}

/// The placement of every live node of `state`, each what
/// [`presentation_element_rect`] and the scroll offset answer for that node.
pub fn presentation_placements(world: &World, state: &MountedUIInstance) -> HashMap<Entity, UIElementPlacement> {
    let frame = canvas_window_frame(world, state);
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let mut placements = HashMap::new();
    for_each_layout_rect(
        view,
        &state.layout_tree,
        &state.inline_layout,
        |node, layout: Option<Rect>| {
            let rect = layout
                .zip(frame)
                .and_then(|(layout, frame)| window_rect(layout, frame))
                .and_then(|rect| element_rect(state, rect))
                .map(dom_rect);
            placements.insert(
                node,
                UIElementPlacement {
                    rect,
                    scroll_offset: node_scroll_offset(view, node),
                },
            );
        },
    );
    placements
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
        element: hit.map_or(0, |(_, node)| entity_to_u64(node)),
        window_x,
        window_y,
        local_x,
        local_y,
    })
}
