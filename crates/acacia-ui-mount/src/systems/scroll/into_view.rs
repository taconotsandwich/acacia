//! Bringing one element into the view of every box that shows it.
//!
//! An element is out of sight because of the boxes above it, so it is brought
//! back by those boxes and not by itself: the nearest one that scrolls puts the
//! element where it was asked to, and each box further out does the same for
//! the box that just moved. A page holding a list holding a row therefore
//! scrolls the list to the row and then the page to the list, which is what
//! makes a row deep inside two scrollers actually visible.
//!
//! Where the element comes to rest is asked for per axis, in the terms CSS uses
//! for it: the block axis is down the page and the inline axis across it.
//! `Nearest` is the one that reads the offset it starts from -- it moves as
//! little as it can, and moves nothing at all when the element is already
//! shown, which is what makes keeping a focused element visible cheap enough to
//! ask for on every move.
//!
//! Nothing here writes an offset itself. Every alignment is turned into the
//! offset a box would have to hold and handed to the same `scroll_to` a wheel
//! goes through, so a box refuses, clamps and reports a movement here exactly
//! as it does there.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UIScrollAlignment;

use crate::ecs_dom::{UIWorldViews, ui_parent};
use crate::mounted::MountedUIInstance;

use super::snap::{SnapIntent, resolved_snapport, snap_area_rect};
use super::{AXES, ScrollAdvance, ScrollArea, area, navigate_scroll, rect_within};

/// Scroll every box between `node` and the root until `node` is shown, and
/// report the pixels each one took immediately plus whether any scroll changed
/// (including starting a smooth scroll).
pub(crate) fn into_view(
    world: &mut World,
    state: &mut MountedUIInstance,
    node: Entity,
    block: UIScrollAlignment,
    inline: UIScrollAlignment,
) -> (Vec<(Entity, [f32; 2])>, bool) {
    // The inline axis runs across the page and the block axis down it, which is
    // the order every pair here is written in.
    let alignment = [inline, block];
    let mut moved = Vec::new();
    let mut changed = false;
    let mut target = node;
    let mut current = ui_parent(world, state.root(), node);
    while let Some(container) = current {
        current = ui_parent(world, state.root(), container);
        let wanted = {
            let views = UIWorldViews::new(world);
            let view = state.scroll_view(&views);
            let overflow = view.dom.style(container).overflow();
            if !overflow.x.scrolls() && !overflow.y.scrolls() {
                continue;
            }
            let (Some(area), Some(rect)) = (area(view, container), rect_within(view, container, target)) else {
                continue;
            };
            let snapport = resolved_snapport(view.dom.style(container), area.viewport);
            let snap_area = snap_area_rect(rect, view.dom.style(target));
            AXES.map(|axis| {
                align(
                    &area,
                    axis,
                    [snapport[axis], snapport[2 + axis]],
                    [snap_area[axis], snap_area[2 + axis]],
                    alignment[axis],
                )
            })
        };
        match navigate_scroll(world, state, container, wanted, SnapIntent::ReSnap) {
            Some(ScrollAdvance::Moved(took)) => {
                moved.push((container, took));
                changed = true;
            }
            Some(ScrollAdvance::StartedSmooth) => {
                changed = true;
            }
            None => {}
        }
        // Whatever the box did, it is the thing the box above it has to show.
        target = container;
    }
    (moved, changed)
}

/// The offset `area` must hold along `axis` for the snap-area run `[start, length]`
/// of its content to sit where `alignment` asks inside the container's `snapport`.
fn align(area: &ScrollArea, axis: usize, snapport: [f32; 2], run: [f32; 2], alignment: UIScrollAlignment) -> f32 {
    let [port_start, port_len] = snapport;
    let [start, length] = run;
    let offset = area.offset[axis];
    match alignment {
        UIScrollAlignment::Start => start - port_start,
        UIScrollAlignment::Center => start - port_start + (length - port_len) / 2.0,
        UIScrollAlignment::End => start + length - (port_start + port_len),
        // As little as it takes: to the near edge when the run is before the
        // snapport, to the far edge when it is after it, and nowhere when it is
        // already inside. A run longer than the snapport comes to rest against
        // the start edge.
        UIScrollAlignment::Nearest => {
            if start < offset + port_start {
                start - port_start
            } else if start + length > offset + port_start + port_len {
                start + length - (port_start + port_len)
            } else {
                offset
            }
        }
    }
}
