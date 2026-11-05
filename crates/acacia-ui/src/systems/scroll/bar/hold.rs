//! What a pointer holding a bar took hold of, and what it does to the box.
//!
//! A press on a bar is remembered on the canvas, because a bar is no node and
//! the capture book binds pointers to elements. What it took hold of decides
//! what the pointer does from then on, wherever it travels, until it lets go.

use acacia_ui_api::{UiPointerButton, UiPointerId};
use acacia_ui_style::ScrollbarTrackPress;

use crate::mounted::MountedUiInstance;
use crate::systems::coordinates::absolute_node_coordinates;
use crate::systems::scroll::{LINE, area, scroll_to};

use super::{BarHit, BarHover, Part, bars};

/// What a pointer holding a bar took hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hold {
    /// The thumb, this far along it, so the thumb stays under the pointer
    /// rather than jumping its own length the moment it moves.
    Thumb(f32),
    /// The bar, where the box's style drags it: where the box and the pointer
    /// were along the axis when it was taken hold of, and how far the box
    /// could go then.
    Drag { offset: f32, point: f32, limit: f32 },
    /// A button, held down until it is let go of.
    Button(usize),
}

/// The bar a pointer is holding, and what it took hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScrollbarGrab {
    pub(crate) pointer: UiPointerId,
    pub(crate) node: u32,
    pub(crate) axis: usize,
    hold: Hold,
}

impl ScrollbarGrab {
    /// What holding the bar does to it: it is drawn hovered wherever the
    /// pointer has travelled, and a button held down is drawn pressed.
    pub(crate) fn hover(&self) -> BarHover {
        let pressed = match self.hold {
            Hold::Button(end) => Some(end),
            Hold::Thumb(_) | Hold::Drag { .. } => None,
        };
        BarHover {
            axis: self.axis,
            button: pressed,
            pressed,
        }
    }
}

/// Act on a `button` press that landed on `hit`, and report the pixels it
/// moved the box by. A hold it starts is left on the canvas, which is where a
/// bar's pointer is remembered.
///
/// A primary press on a button holds it down and moves nothing yet. Where the
/// box's style drags its bar, a primary press anywhere else on it takes hold
/// of the bar where it landed and moves nothing yet either. Otherwise a press
/// on the thumb takes hold of it and moves nothing yet, and a press on the
/// track pages once toward the press and holds nothing, so a pointer left down
/// on the track does not run away with the box.
pub(crate) fn press(
    state: &mut MountedUiInstance,
    pointer: UiPointerId,
    button: UiPointerButton,
    hit: BarHit,
    point: [f32; 2],
) -> Option<(u32, [f32; 2])> {
    let view = state.scroll_view();
    let coordinates =
        absolute_node_coordinates(view.dom, view.layout_tree, view.inline_layout, hit.node)?;
    let point = coordinates.transform.inverse()?.apply(point);
    let axis = hit.axis;
    let area = area(view, hit.node)?;
    let primary = button == UiPointerButton::Primary;
    let drags = view.dom.style(hit.node).scrollbar.track_press == ScrollbarTrackPress::Drag;
    let hold = match hit.part {
        Part::Button(end) => primary.then_some(Hold::Button(end)),
        Part::Thumb | Part::Track if drags => primary.then_some(Hold::Drag {
            offset: area.offset[axis],
            point: point[axis],
            limit: area.limit()[axis],
        }),
        Part::Thumb => Some(Hold::Thumb(point[axis] - hit.bar.thumb[axis])),
        Part::Track => {
            let towards = if point[axis] < hit.bar.thumb[axis] {
                -1.0
            } else {
                1.0
            };
            let mut wanted = area.offset;
            wanted[axis] += towards * area.page(axis);
            return Some((hit.node, scroll_to(state, hit.node, wanted)?));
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
///
/// A held thumb puts the box where the thumb now points. A bar held where the
/// box's style drags it moves the box by as much as the pointer has travelled
/// since it took hold, at the rate the thumb, at the length it is drawn at,
/// travels the track -- but only when the pointer `moved`, and a move that
/// finds the box with a different room than it had takes hold again where the
/// pointer is rather than move the box, so content that changes under a drag
/// never jumps it. A held button moves nothing until it is let go of.
pub(crate) fn drag(
    state: &mut MountedUiInstance,
    grab: ScrollbarGrab,
    point: [f32; 2],
    moved: bool,
) -> Option<(u32, [f32; 2])> {
    let axis = grab.axis;
    let view = state.scroll_view();
    let coordinates =
        absolute_node_coordinates(view.dom, view.layout_tree, view.inline_layout, grab.node)?;
    let rect = coordinates.border_box;
    let point = coordinates.transform.inverse()?.apply(point);
    let area = area(view, grab.node)?;
    let bar = bars(
        view,
        grab.node,
        &area,
        [rect.x, rect.y, rect.width, rect.height],
    )[axis]?;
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
    Some((grab.node, scroll_to(state, grab.node, target)?))
}

/// Act on the pointer holding `grab` letting go over `hit`, and report the
/// pixels it moved the box by: a button let go of over itself was clicked, and
/// moves the box one step toward its end of the bar.
pub(crate) fn release(
    state: &mut MountedUiInstance,
    grab: ScrollbarGrab,
    hit: BarHit,
) -> Option<(u32, [f32; 2])> {
    let Hold::Button(end) = grab.hold else {
        return None;
    };
    if (hit.node, hit.axis, hit.part) != (grab.node, grab.axis, Part::Button(end)) {
        return None;
    }
    let area = area(state.scroll_view(), grab.node)?;
    let step = state.nodes[grab.node as usize]
        .computed_style
        .scrollbar
        .button_step
        .or(LINE);
    let mut wanted = area.offset;
    wanted[grab.axis] += if end == 0 { -step } else { step };
    Some((grab.node, scroll_to(state, grab.node, wanted)?))
}
