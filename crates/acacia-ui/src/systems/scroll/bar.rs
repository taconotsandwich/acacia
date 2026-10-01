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
//!
//! How a bar looks is its owner's `scrollbar-*` style, where `auto` is the
//! bar below. A bar a pointer is on, or is dragging the thumb of, is drawn
//! hovered.

use acacia_ui_api::UiPointerId;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UiRectInstance;
use acacia_ui_style::{
    ComputedStyle, Display, ScrollbarColor, ScrollbarStyle, ScrollbarVisibility, Visibility,
};

use crate::mounted::MountedUiInstance;
use crate::systems::coordinates::{absolute_node_coordinates, node_coordinates, ChildSpace};

use super::{area, scroll_to, ScrollArea, ScrollView, AXES};

/// How deep a bar is drawn where its box says `auto`, in logical pixels.
const SIZE: f32 = 12.0;
/// The shortest a thumb is drawn where its box says `auto`, so a very long
/// page still leaves something to take hold of.
const MIN_THUMB: f32 = 24.0;
/// The track's fill where its box says `auto`: dark enough to say where the
/// bar is, faint enough to leave the content under it legible.
pub(crate) const TRACK_FILL: [f32; 4] = [0.0, 0.0, 0.0, 0.06];
/// The thumb's fill where its box says `auto`.
pub(crate) const THUMB_FILL: [f32; 4] = [0.0, 0.0, 0.0, 0.35];

/// One axis's bar of one box, in canvas coordinates.
///
/// Both rectangles are `[x, y, width, height]`. The track is the whole strip
/// the bar takes, and the thumb lies inside it: its length says what fraction
/// of the content is on screen, and its position along the track which
/// fraction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scrollbar {
    pub(crate) track: [f32; 4],
    pub(crate) thumb: [f32; 4],
    /// Where along the axis the thumb starts with the content at its start,
    /// and how much further it goes with the content at its end.
    travel: [f32; 2],
}

/// The lengths one bar is drawn at, read from its owner's style for the state
/// it is in.
#[derive(Clone, Copy)]
struct Look {
    size: f32,
    thumb_size: f32,
    thumb_inset: f32,
    track_inset: f32,
    thumb_min_length: f32,
}

impl Look {
    fn of(style: &ScrollbarStyle, hovered: bool) -> Self {
        let size = style.size.or(SIZE);
        let thumb_inset = style.thumb_inset.or(0.0);
        let resting = style.thumb_size.or((size - thumb_inset).max(0.0));
        Self {
            size,
            thumb_size: if hovered {
                style.hover_thumb_size.or(resting)
            } else {
                resting
            },
            thumb_inset,
            track_inset: style.track_inset.or(0.0),
            thumb_min_length: style.thumb_min_length.or(MIN_THUMB),
        }
    }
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

/// The bars `area` shows inside the `border_box` of a box styled by `style`,
/// by axis, with the bar along `hovered` drawn hovered.
///
/// A box showing both keeps them out of each other's way: each track stops one
/// bar's depth short of the corner they would otherwise share.
pub(crate) fn bars(
    area: &ScrollArea,
    style: &ComputedStyle,
    hovered: Option<usize>,
    border_box: [f32; 4],
) -> [Option<Scrollbar>; 2] {
    let visibility = visibility(style);
    let shown = AXES.map(|axis| shown(area, visibility, axis));
    AXES.map(|axis| {
        let look = Look::of(&style.scrollbar, hovered == Some(axis));
        let corner = if shown[1 - axis] { look.size } else { 0.0 };
        shown[axis].then(|| bar(area, axis, border_box, corner, look))
    })
}

/// One axis's bar, with `corner` taken off the far end of its track for the
/// other axis's bar.
fn bar(area: &ScrollArea, axis: usize, border_box: [f32; 4], corner: f32, look: Look) -> Scrollbar {
    let cross = 1 - axis;
    let far = border_box[cross] + border_box[2 + cross];
    let mut track = [0.0f32; 4];
    // Along the axis the track runs the length of the box; across it, the
    // track sits at the far edge and is one bar deep.
    track[axis] = border_box[axis];
    track[cross] = far - look.size;
    track[2 + axis] = (border_box[2 + axis] - corner).max(0.0);
    track[2 + cross] = look.size;

    let length = track[2 + axis];
    let room = (length - 2.0 * look.track_inset).max(0.0);
    // What fraction of the content is on screen is what fraction of its room
    // the thumb takes, down to a length a pointer can still catch.
    let visible = if area.content[axis] > 0.0 {
        (area.viewport[axis] / area.content[axis]).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let thumb_length = (room * visible).max(look.thumb_min_length.min(length));
    let limit = area.limit()[axis];
    let travel = [
        track[axis] + look.track_inset,
        (room - thumb_length).max(0.0),
    ];
    let along = if limit > 0.0 {
        travel[1] * (area.offset[axis] / limit).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut thumb = [0.0f32; 4];
    thumb[axis] = travel[0] + along;
    thumb[cross] = far - look.thumb_inset - look.thumb_size;
    thumb[2 + axis] = thumb_length;
    thumb[2 + cross] = look.thumb_size;
    Scrollbar {
        track,
        thumb,
        travel,
    }
}

/// Draw the bar along `hovered.1` of the box `hovered.0` hovered and every
/// other bar at rest, repainting each box whose bar changed.
pub(crate) fn hover(state: &mut MountedUiInstance, hovered: Option<(u32, usize)>) {
    if state.scrollbar_hover == hovered {
        return;
    }
    for (node, _) in [state.scrollbar_hover, hovered].into_iter().flatten() {
        if let Some(mounted) = state.nodes.get_mut(node as usize) {
            mounted.scrollbar_hover = None;
            mounted.dirty.insert(DirtyFlags::PAINT_DIRTY);
        }
    }
    if let Some(mounted) = hovered.and_then(|(node, _)| state.nodes.get_mut(node as usize)) {
        mounted.scrollbar_hover = hovered.map(|(_, axis)| axis);
    }
    state.scrollbar_hover = hovered;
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
        style,
        view.dom.nodes[idx as usize].scrollbar_hover,
        [layout.x, layout.y, layout.width, layout.height],
    );
    for (axis, bar) in bars.iter().enumerate() {
        let Some(bar) = *bar else { continue };
        if !covers(bar.track, point) {
            continue;
        }
        // The thumb is taken hold of anywhere across the bar, however thin
        // it is drawn.
        let along = point[axis] - bar.thumb[axis];
        let part = if (0.0..=bar.thumb[2 + axis]).contains(&along) {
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
    let bar = bars(
        &area,
        view.dom.style(grab.node),
        Some(axis),
        [rect.x, rect.y, rect.width, rect.height],
    )[axis]?;
    let [start, travel] = bar.travel;
    if travel <= 0.0 {
        return None;
    }
    let along = (point[axis] - grab.grab - start) / travel;
    let mut wanted = area.offset;
    wanted[axis] = along.clamp(0.0, 1.0) * area.limit()[axis];
    Some((grab.node, scroll_to(state, grab.node, wanted)?))
}

/// Hand each rectangle `node`'s bars paint to `push`, track before thumb.
///
/// Nothing here is cached: the geometry cache is keyed by node index and a bar
/// has none, so a bar is derived again every time its owner is drawn. Its
/// owner is repainted whenever it scrolls, which is exactly when a thumb
/// moves, and whenever its bar is hovered or left.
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
    let hovered = view.dom.nodes[node as usize].scrollbar_hover;
    let look = &style.scrollbar;
    let radius = look.radius.or(0.0);
    let resting = fill(look.track_color, TRACK_FILL);
    for (axis, bar) in bars(&area, style, hovered, border_box)
        .into_iter()
        .enumerate()
    {
        let Some(bar) = bar else { continue };
        let track = if hovered == Some(axis) {
            fill(look.hover_track_color, resting)
        } else {
            resting
        };
        push_rect(&mut push, bar.track, track, radius);
        push_rect(
            &mut push,
            bar.thumb,
            fill(look.thumb_color, THUMB_FILL),
            radius,
        );
    }
}

/// The linear fill `color` paints, with `auto` painting `fallback`.
fn fill(color: ScrollbarColor, fallback: [f32; 4]) -> [f32; 4] {
    color.authored().map_or(fallback, |color| {
        crate::systems::paint::linear_rgba(color, 1.0)
    })
}

/// Hand `rect` to `push` filled with `color`, its corners rounded by `radius`
/// held to half its depth. A rectangle that would paint nothing is not drawn.
fn push_rect(push: &mut impl FnMut(UiRectInstance), rect: [f32; 4], color: [f32; 4], radius: f32) {
    if color[3] <= 0.0 || rect[2] <= 0.0 || rect[3] <= 0.0 {
        return;
    }
    let radius = radius.min(rect[2].min(rect[3]) / 2.0);
    let (position, size) = ([rect[0], rect[1]], [rect[2], rect[3]]);
    push(if radius > 0.0 {
        UiRectInstance::fill(position, size, color, [radius; 4])
    } else {
        UiRectInstance::solid(position, size, color)
    });
}
