//! What a pointer holding a bar took hold of, and what it does to the box.
//!
//! A press on a bar is remembered on the canvas, because a bar is no node and
//! the capture book binds pointers to elements. What it took hold of decides
//! what the pointer does from then on, wherever it travels, until it lets go.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UIPointerButton, UIPointerId};

use crate::ecs_dom::UIWorldViews;
use crate::mounted::MountedUIInstance;
use crate::systems::coordinates::absolute_node_coordinates;
use crate::systems::scroll::snap::SnapIntent;
use crate::systems::scroll::{area, navigate_to, scroll_to, wheel};

use super::{BarHit, BarHover, Part, bars};

/// The bar a pointer is holding, and where along the thumb it took hold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarGrab {
    pub pointer: UIPointerId,
    pub node: Entity,
    pub axis: usize,
    /// Offset along the thumb where the press landed, so dragging keeps the
    /// thumb under the pointer instead of jumping by its own length.
    thumb_offset: f32,
}

impl ScrollbarGrab {
    /// What holding the bar does to it: its thumb stays hovered and active
    /// wherever the pointer has travelled.
    pub fn hover(&self) -> BarHover {
        BarHover {
            axis: self.axis,
            part: Part::Thumb,
            pressed: Some(Part::Thumb),
        }
    }
}

/// Act on a `button` press that landed on `hit`, and report the pixels it
/// moved the box by. A thumb press starts a hold on the canvas; a track press
/// pages toward the pointer.
pub fn press(
    world: &mut World,
    state: &mut MountedUIInstance,
    pointer: UIPointerId,
    button: UIPointerButton,
    hit: BarHit,
    point: [f32; 2],
) -> Option<(Entity, [f32; 2])> {
    if button != UIPointerButton::Primary {
        return None;
    }
    let axis = hit.axis;
    let (point, area) = {
        let views = UIWorldViews::new(world);
        let view = state.scroll_view(&views);
        let coordinates = absolute_node_coordinates(view.dom, view.layout_tree, view.inline_layout, hit.node)?;
        let point = coordinates.transform.inverse()?.apply(point);
        let area = area(view, hit.node)?;
        (point, area)
    };
    match hit.part {
        Part::Thumb => {
            state.scrollbar_grab = Some(ScrollbarGrab {
                pointer,
                node: hit.node,
                axis,
                thumb_offset: point[axis] - hit.bar.thumb[axis],
            });
            None
        }
        Part::Track => {
            let towards = if point[axis] < hit.bar.thumb[axis] { -1.0 } else { 1.0 };
            let mut wanted = area.offset;
            wanted[axis] += towards * area.page(axis);
            let intent = SnapIntent::Directional { origin: area.offset };
            navigate_to(world, state, hit.node, wanted, intent).map(|took| (hit.node, took))
        }
    }
}

/// Put the held box where the pointer holding its thumb now has it, and report
/// the pixels it moved by.
pub fn drag(
    world: &mut World,
    state: &mut MountedUIInstance,
    grab: ScrollbarGrab,
    point: [f32; 2],
) -> Option<(Entity, [f32; 2])> {
    let axis = grab.axis;
    let target = {
        let views = UIWorldViews::new(world);
        let view = state.scroll_view(&views);
        let coordinates = absolute_node_coordinates(view.dom, view.layout_tree, view.inline_layout, grab.node)?;
        let rect = coordinates.border_box;
        let point = coordinates.transform.inverse()?.apply(point);
        let area = area(view, grab.node)?;
        let bar = bars(
            view,
            grab.node,
            &area,
            [rect.x(), rect.y(), rect.width(), rect.height()],
        )[axis]?;
        let [start, travel] = bar.travel;
        if travel <= 0.0 {
            return None;
        }
        let limit = area.limit()[axis];
        let wanted = ((point[axis] - grab.thumb_offset - start) / travel).clamp(0.0, 1.0) * limit;
        let mut target = area.offset;
        target[axis] = wanted;
        target
    };
    let moved = scroll_to(world, state, grab.node, target)?;
    wheel::mark_needs_snap(world, state, grab.node);
    Some((grab.node, moved))
}
