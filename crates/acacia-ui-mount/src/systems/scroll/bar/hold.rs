//! What a pointer holding a bar took hold of, and what it does to the box.
//!
//! A press on a bar is remembered on the canvas, because a bar is no node and
//! the capture book binds pointers to elements. What it took hold of decides
//! what the pointer does from then on, wherever it travels, until it lets go.

use acacia_ui_api::{UiPointerButton, UiPointerId};
use acacia_ui_style::{PseudoElement, PseudoState, ScrollbarTrackPress};

use crate::mounted::MountedUIInstance;
use crate::systems::coordinates::absolute_node_coordinates;
use crate::systems::scroll::snap::SnapIntent;
use crate::systems::scroll::{LINE, area, navigate_to, scroll_to, wheel};

use super::{BarHit, BarHover, Part, bars};

/// What a pointer holding a bar took hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hold {
    /// The thumb, this far along it, so the thumb stays under the pointer
    /// rather than jumping its own length the moment it moves.
    Thumb(f32),
    /// The bar, where the box's style drags it: what part took hold, where the
    /// box and the pointer were along the axis then, and how far the box could go.
    Drag {
        part: Part,
        offset: f32,
        point: f32,
        limit: f32,
    },
    /// A button, held down until it is let go of.
    Button(usize),
}

/// The bar a pointer is holding, and what it took hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarGrab {
    pub pointer: UiPointerId,
    pub node: u32,
    pub axis: usize,
    hold: Hold,
}

impl ScrollbarGrab {
    /// What holding the bar does to it: its held part stays hovered and active
    /// wherever the pointer has travelled.
    pub fn hover(&self) -> BarHover {
        let part = match self.hold {
            Hold::Thumb(_) => Part::Thumb,
            Hold::Drag { part, .. } => part,
            Hold::Button(end) => Part::Button(end),
        };
        BarHover {
            axis: self.axis,
            part,
            pressed: Some(part),
        }
    }
}

/// Act on a `button` press that landed on `hit`, and report the pixels it
/// moved the box by. A hold it starts is left on the canvas, which is where a
/// bar's pointer is remembered.
pub fn press(
    state: &mut MountedUIInstance,
    pointer: UiPointerId,
    button: UiPointerButton,
    hit: BarHit,
    point: [f32; 2],
) -> Option<(u32, [f32; 2])> {
    let view = state.scroll_view();
    let coordinates = absolute_node_coordinates(view.dom, view.layout_tree, view.inline_layout, hit.node)?;
    let point = coordinates.transform.inverse()?.apply(point);
    let axis = hit.axis;
    let area = area(view, hit.node)?;
    let primary = button == UiPointerButton::Primary;
    let track_style = view.dom.parts.get(hit.node, PseudoElement::ScrollbarTrack);
    let drags = track_style
        .unwrap_or_else(|| view.dom.style(hit.node))
        .acacia_scrollbar_track_press
        == ScrollbarTrackPress::Drag;
    let hold = match hit.part {
        Part::Button(end) => primary.then_some(Hold::Button(end)),
        Part::Thumb | Part::Track if drags => primary.then_some(Hold::Drag {
            part: hit.part,
            offset: area.offset[axis],
            point: point[axis],
            limit: area.limit()[axis],
        }),
        Part::Thumb => Some(Hold::Thumb(point[axis] - hit.bar.thumb[axis])),
        Part::Track => {
            let towards = if point[axis] < hit.bar.thumb[axis] { -1.0 } else { 1.0 };
            let mut wanted = area.offset;
            wanted[axis] += towards * area.page(axis);
            let intent = SnapIntent::Directional { origin: area.offset };
            return navigate_to(state, hit.node, wanted, intent).map(|took| (hit.node, took));
        }
    };
    state.scrollbar_grab = hold.map(|hold| ScrollbarGrab {
        pointer,
        node: hit.node,
        axis,
        hold,
    });
    None
}

/// Put the held box where the pointer holding its bar now has it, and report
/// the pixels it moved by.
pub fn drag(
    state: &mut MountedUIInstance,
    grab: ScrollbarGrab,
    point: [f32; 2],
    moved: bool,
) -> Option<(u32, [f32; 2])> {
    let axis = grab.axis;
    let view = state.scroll_view();
    let coordinates = absolute_node_coordinates(view.dom, view.layout_tree, view.inline_layout, grab.node)?;
    let rect = coordinates.border_box;
    let point = coordinates.transform.inverse()?.apply(point);
    let area = area(view, grab.node)?;
    let bar = bars(view, grab.node, &area, [rect.x, rect.y, rect.width, rect.height])[axis]?;
    let [start, travel] = bar.travel;
    let limit = area.limit()[axis];
    let wanted = match grab.hold {
        Hold::Thumb(grabbed) => {
            if travel <= 0.0 {
                return None;
            }
            ((point[axis] - grabbed - start) / travel).clamp(0.0, 1.0) * limit
        }
        Hold::Drag {
            part,
            offset,
            point: from,
            limit: held,
        } => {
            if !moved {
                return None;
            }
            if held != limit {
                state.scrollbar_grab = Some(ScrollbarGrab {
                    hold: Hold::Drag {
                        part,
                        offset: area.offset[axis],
                        point: point[axis],
                        limit,
                    },
                    ..grab
                });
                return None;
            }
            if travel <= 0.0 {
                return None;
            }
            offset + (point[axis] - from) * limit / travel
        }
        Hold::Button(_) => return None,
    };
    let mut target = area.offset;
    target[axis] = wanted;
    let moved = scroll_to(state, grab.node, target)?;
    wheel::mark_needs_snap(state, grab.node);
    Some((grab.node, moved))
}

/// Act on the pointer holding `grab` letting go over `hit`, and report the
/// pixels it moved the box by: a button let go of over itself was clicked, and
/// moves the box one step toward its end of the bar.
pub fn release(state: &mut MountedUIInstance, grab: ScrollbarGrab, hit: BarHit) -> Option<(u32, [f32; 2])> {
    let Hold::Button(end) = grab.hold else {
        return None;
    };
    if (hit.node, hit.axis, hit.part) != (grab.node, grab.axis, Part::Button(end)) {
        return None;
    }
    let view = state.scroll_view();
    let area = area(view, grab.node)?;
    let step = view
        .dom
        .parts
        .get_in_state(
            grab.node,
            PseudoElement::ScrollbarButton,
            PseudoState::HOVER | PseudoState::ACTIVE,
        )
        .or_else(|| view.dom.parts.get(grab.node, PseudoElement::ScrollbarButton))
        .unwrap_or_else(|| view.dom.style(grab.node))
        .acacia_scrollbar_step
        .or(LINE);
    let mut wanted = area.offset;
    wanted[grab.axis] += if end == 0 { -step } else { step };
    let intent = SnapIntent::Directional { origin: area.offset };
    navigate_to(state, grab.node, wanted, intent).map(|took| (grab.node, took))
}
