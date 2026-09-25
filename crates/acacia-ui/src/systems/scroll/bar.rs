//! The scrollbars a box that scrolls derives.
//!
//! A scrollbar is not a node. It is derived from the same [`ScrollArea`] a
//! wheel is routed against, exists only while that area says it should, and is
//! addressed by its owner and its axis rather than by any handle: nothing in
//! the document holds one, no query answers with one, and no binding or
//! extension can reach one. That is the whole point -- a box gets a scrollbar
//! by scrolling, not by being authored with one, so no document can be written
//! that disagrees with what it scrolls.
//!
//! The bars are drawn over the box's own edge rather than given room of their
//! own. Nothing is laid out again when one appears, which is what lets `auto`
//! decide per frame whether the axis has anywhere to go without layout ever
//! having to know the answer in advance.
//!
//! What a pointer does to one is stated here and applied through the seam
//! above: dragging the thumb puts the box where the thumb now points, and
//! pressing the track pages toward the press. Neither writes an offset itself.

use acacia_ui_api::UiPointerId;
use acacia_ui_paint::UiRectInstance;
use acacia_ui_style::{ComputedStyle, Display, ScrollbarVisibility, Visibility};

use crate::mounted::MountedUiInstance;
use crate::systems::coordinates::{absolute_node_coordinates, node_coordinates, ChildSpace};

use super::{area, scroll_to, ScrollArea, ScrollView, AXES};

/// How thick a bar is drawn, in logical pixels.
pub(crate) const THICKNESS: f32 = 12.0;
/// The shortest a thumb is drawn, so a very long page still leaves something
/// to take hold of.
const MIN_THUMB: f32 = 24.0;
/// The track's fill: dark enough to say where the bar is, faint enough to
/// leave the content under it legible.
pub(crate) const TRACK_FILL: [f32; 4] = [0.0, 0.0, 0.0, 0.06];
/// The thumb's fill.
pub(crate) const THUMB_FILL: [f32; 4] = [0.0, 0.0, 0.0, 0.35];

/// One axis's bar of one box, in canvas coordinates.
///
/// Both rectangles are `[x, y, width, height]`. The thumb is always inside the
/// track, and its length says what fraction of the content is on screen while
/// its position along the track says which fraction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scrollbar {
    pub(crate) track: [f32; 4],
    pub(crate) thumb: [f32; 4],
}

/// The part of a bar a point landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// The thumb, which a press takes hold of.
    Thumb,
    /// The track beside it, which a press pages along.
    Track,
}

/// The bar a point landed on, and what part of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BarHit {
    pub(crate) node: u32,
    pub(crate) axis: usize,
    pub(crate) part: Part,
    pub(crate) bar: Scrollbar,
}

/// What a pointer holding a thumb took hold of.
///
/// The grab is how far along the thumb the press landed, so the thumb stays
/// under the pointer rather than jumping its own length the moment it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScrollbarGrab {
    pub(crate) pointer: UiPointerId,
    pub(crate) node: u32,
    pub(crate) axis: usize,
    grab: f32,
}

/// Whether `axis` shows a bar at all.
fn shown(area: &ScrollArea, visibility: ScrollbarVisibility, axis: usize) -> bool {
    let scrolls = [area.axes.x.scrolls(), area.axes.y.scrolls()][axis];
    match visibility {
        ScrollbarVisibility::Hidden => false,
        ScrollbarVisibility::Always => scrolls,
        ScrollbarVisibility::Auto => scrolls && area.limit()[axis] > 0.0,
    }
}

/// Which bars the box styled by `style` shows. A box `visibility` hides draws
/// nothing, so it shows none, whatever `scrollbar-visibility` says.
fn visibility(style: &ComputedStyle) -> ScrollbarVisibility {
    if style.visibility == Visibility::Hidden {
        ScrollbarVisibility::Hidden
    } else {
        style.scrollbar_visibility
    }
}

/// The bars `area` shows inside `border_box`, by axis.
///
/// A box showing both keeps them out of each other's way: each track stops one
/// thickness short of the corner they would otherwise share.
pub(crate) fn bars(
    area: &ScrollArea,
    visibility: ScrollbarVisibility,
    border_box: [f32; 4],
) -> [Option<Scrollbar>; 2] {
    let shown = AXES.map(|axis| shown(area, visibility, axis));
    AXES.map(|axis| {
        let corner = if shown[1 - axis] { THICKNESS } else { 0.0 };
        shown[axis].then(|| bar(area, axis, border_box, corner))
    })
}

/// One axis's bar, with `corner` taken off the far end of its track for the
/// other axis's bar.
fn bar(area: &ScrollArea, axis: usize, border_box: [f32; 4], corner: f32) -> Scrollbar {
    let cross = 1 - axis;
    let mut track = [0.0f32; 4];
    // Along the axis the track runs the length of the box; across it, the
    // track sits at the far edge and is one thickness deep.
    track[axis] = border_box[axis];
    track[cross] = border_box[cross] + border_box[2 + cross] - THICKNESS;
    track[2 + axis] = (border_box[2 + axis] - corner).max(0.0);
    track[2 + cross] = THICKNESS;

    let length = track[2 + axis];
    // What fraction of the content is on screen is what fraction of the track
    // the thumb takes, down to a length a pointer can still catch.
    let visible = if area.content[axis] > 0.0 {
        (area.viewport[axis] / area.content[axis]).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let thumb_length = (length * visible).max(MIN_THUMB.min(length));
    let limit = area.limit()[axis];
    let travel = (length - thumb_length).max(0.0);
    let along = if limit > 0.0 {
        travel * (area.offset[axis] / limit).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut thumb = track;
    thumb[axis] = track[axis] + along;
    thumb[2 + axis] = thumb_length;
    Scrollbar { track, thumb }
}

/// Whether `rect` covers `point`.
fn covers(rect: [f32; 4], point: [f32; 2]) -> bool {
    point[0] >= rect[0]
        && point[0] <= rect[0] + rect[2]
        && point[1] >= rect[1]
        && point[1] <= rect[1] + rect[3]
}

/// The bar under `point`, or `None` where the point is on no bar.
///
/// A bar is drawn after everything its owner contains, so where bars overlap
/// the one belonging to the outermost box is the one on top -- and the one a
/// pointer meets. The walk therefore takes the last match in paint order.
pub(crate) fn hit(view: ScrollView<'_>, root: u32, point: [f32; 2]) -> Option<BarHit> {
    let mut found = None;
    walk(view, root, ChildSpace::root(), point, &mut found);
    found
}

fn walk(
    view: ScrollView<'_>,
    idx: u32,
    space: ChildSpace,
    point: [f32; 2],
    found: &mut Option<BarHit>,
) {
    let style = view.dom.style(idx);
    if style.display == Display::None {
        return;
    }
    let Some(coordinates) =
        node_coordinates(view.dom, view.layout_tree, view.inline_layout, idx, space)
    else {
        return;
    };
    crate::systems::for_each_child_in_paint_order(view.dom, idx, |child| {
        walk(view, child, ChildSpace::from(coordinates), point, found);
    });
    let Some(inverse) = coordinates.transform.inverse() else {
        return;
    };
    let point = inverse.apply(point);
    let overflow = style.overflow();
    if !overflow.x.scrolls() && !overflow.y.scrolls() {
        return;
    }
    let Some(area) = area(view, idx) else {
        return;
    };
    let layout = coordinates.border_box;
    let bars = bars(
        &area,
        visibility(style),
        [layout.x, layout.y, layout.width, layout.height],
    );
    for (axis, bar) in bars.iter().enumerate() {
        let Some(bar) = *bar else { continue };
        if !covers(bar.track, point) {
            continue;
        }
        let part = if covers(bar.thumb, point) {
            Part::Thumb
        } else {
            Part::Track
        };
        *found = Some(BarHit {
            node: idx,
            axis,
            part,
            bar,
        });
    }
}

/// Act on a press that landed on `hit`, and report the pixels it moved the box
/// by. A hold it starts is left on the canvas, which is where a bar's pointer
/// is remembered.
///
/// A press on the thumb takes hold of it and moves nothing yet. A press on the
/// track pages once toward the press and holds nothing, so a pointer left down
/// on the track does not run away with the box.
pub(crate) fn press(
    state: &mut MountedUiInstance,
    pointer: UiPointerId,
    hit: BarHit,
    point: [f32; 2],
) -> Option<(u32, [f32; 2])> {
    let view = state.scroll_view();
    let coordinates =
        absolute_node_coordinates(view.dom, view.layout_tree, view.inline_layout, hit.node)?;
    let point = coordinates.transform.inverse()?.apply(point);
    let axis = hit.axis;
    match hit.part {
        Part::Thumb => {
            state.scrollbar_grab = Some(ScrollbarGrab {
                pointer,
                node: hit.node,
                axis,
                grab: point[axis] - hit.bar.thumb[axis],
            });
            None
        }
        Part::Track => {
            let area = area(state.scroll_view(), hit.node)?;
            let towards = if point[axis] < hit.bar.thumb[axis] {
                -1.0
            } else {
                1.0
            };
            let mut wanted = area.offset;
            wanted[axis] += towards * area.page(axis);
            Some((hit.node, scroll_to(state, hit.node, wanted)?))
        }
    }
}

/// Put the held box where the thumb the pointer is dragging now points, and
/// report the pixels it moved by.
pub(crate) fn drag(
    state: &mut MountedUiInstance,
    grab: ScrollbarGrab,
    point: [f32; 2],
) -> Option<(u32, [f32; 2])> {
    let axis = grab.axis;
    let view = state.scroll_view();
    let coordinates =
        absolute_node_coordinates(view.dom, view.layout_tree, view.inline_layout, grab.node)?;
    let rect = coordinates.border_box;
    let point = coordinates.transform.inverse()?.apply(point);
    let area = area(view, grab.node)?;
    let shown = visibility(view.dom.style(grab.node));
    let bar = bars(&area, shown, [rect.x, rect.y, rect.width, rect.height])[axis]?;
    let travel = (bar.track[2 + axis] - bar.thumb[2 + axis]).max(0.0);
    if travel <= 0.0 {
        return None;
    }
    let along = (point[axis] - grab.grab - bar.track[axis]) / travel;
    let mut wanted = area.offset;
    wanted[axis] = along.clamp(0.0, 1.0) * area.limit()[axis];
    Some((grab.node, scroll_to(state, grab.node, wanted)?))
}

/// Hand each rectangle `node`'s bars paint to `push`, track before thumb.
///
/// Nothing here is cached: the geometry cache is keyed by node index and a bar
/// has none, so a bar is derived again every time its owner is drawn. Its
/// owner is repainted whenever it scrolls, which is exactly when a thumb
/// moves.
pub(crate) fn for_each_rect(
    view: ScrollView<'_>,
    node: u32,
    border_box: [f32; 4],
    mut push: impl FnMut(UiRectInstance),
) {
    let style = view.dom.style(node);
    let overflow = style.overflow();
    if !overflow.x.scrolls() && !overflow.y.scrolls() {
        return;
    }
    let Some(area) = area(view, node) else {
        return;
    };
    for bar in bars(&area, visibility(style), border_box)
        .into_iter()
        .flatten()
    {
        push(UiRectInstance::solid(
            [bar.track[0], bar.track[1]],
            [bar.track[2], bar.track[3]],
            TRACK_FILL,
        ));
        push(UiRectInstance::solid(
            [bar.thumb[0], bar.thumb[1]],
            [bar.thumb[2], bar.thumb[3]],
            THUMB_FILL,
        ));
    }
}
