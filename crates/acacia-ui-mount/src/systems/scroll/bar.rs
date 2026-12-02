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
//! above: dragging the thumb puts the box where the thumb now points; pressing
//! the track pages toward the press, or, where the box's style says `drag`,
//! drags the box at the thumb's rate from wherever the press landed; and a
//! click on either button moves the box a step toward that end. None writes an
//! offset itself.
//!
//! How a bar looks is its owner's `scrollbar-*` style, where `auto` is the
//! bar below. A bar a pointer is on, or is holding, is drawn hovered, with its
//! buttons; and where the style eases any part of it, the bar is drawn where
//! [`motion`] has got it to rather than where its state says it is headed.

mod button;
mod hold;
mod motion;

pub use hold::{ScrollbarGrab, drag, press, release};
pub(crate) use motion::BarMotions;
pub use motion::step;

use acacia_ui_layout::{DEFAULT_SCROLLBAR_WIDTH, DirtyFlags, THIN_SCROLLBAR_WIDTH};
use acacia_ui_paint::{UiPathVertex, UiRectInstance};
use acacia_ui_style::{
    AutoColor, ComputedStyle, Display, ScrollbarColors, ScrollbarVisibility, ScrollbarWidth, Visibility,
};

use crate::mounted::MountedUiInstance;
use crate::systems::coordinates::{ChildSpace, absolute_node_coordinates, node_coordinates};

use super::{AXES, ScrollArea, ScrollView, area};
use button::Buttons;
use motion::{Icon, Pose};

/// How deep a bar is drawn where its box says `auto`, in logical pixels.
const SIZE: f32 = DEFAULT_SCROLLBAR_WIDTH;
/// How deep a bar is drawn where its box says `thin`, in logical pixels.
const THIN_SIZE: f32 = THIN_SCROLLBAR_WIDTH;
/// The shortest a thumb is drawn where its box says `auto`, so a very long
/// page still leaves something to take hold of.
const MIN_THUMB: f32 = 24.0;
/// The track's fill where its box says `auto`: dark enough to say where the
/// bar is, faint enough to leave the content under it legible.
pub const TRACK_FILL: [f32; 4] = [0.0, 0.0, 0.0, 0.06];
/// The thumb's fill where its box says `auto`.
pub const THUMB_FILL: [f32; 4] = [0.0, 0.0, 0.0, 0.35];

/// One axis's bar of one box, in canvas coordinates.
///
/// Both rectangles are `[x, y, width, height]`. The track is the whole strip
/// the bar takes, and the thumb lies inside it: its length says what fraction
/// of the content is on screen, and its position along the track which
/// fraction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scrollbar {
    pub track: [f32; 4],
    pub thumb: [f32; 4],
    /// Where along the axis the thumb starts with the content at its start,
    /// and how much further it goes with the content at its end.
    travel: [f32; 2],
    /// The buttons the bar has, if its style draws any, and the box each of
    /// them takes, start then end. A button is there to be pressed whether it
    /// is drawn or not.
    buttons: Option<(Buttons, [[f32; 4]; 2])>,
    /// The look the bar's state asks for.
    target: Pose,
    /// The look it is drawn at: the target, or wherever easing has got it to.
    pose: Pose,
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
    buttons: Option<Buttons>,
    icons: [Icon; 2],
}

impl Look {
    /// The look of the bar along `axis`, where `hover` is what a pointer is
    /// doing to its owner's bars.
    fn of(computed: &ComputedStyle, axis: usize, hover: Option<BarHover>) -> Self {
        let style = &computed.scrollbar;
        let hover = hover.filter(|hover| hover.axis == axis);
        let default_size = match computed.scrollbar_width {
            ScrollbarWidth::Auto => SIZE,
            ScrollbarWidth::Thin => THIN_SIZE,
            ScrollbarWidth::None => 0.0,
        };
        let size = style.size.or(default_size);
        let thumb_inset = style.thumb_inset.or(0.0);
        let resting = style.thumb_size.or((size - thumb_inset).max(0.0));
        let buttons = Buttons::of(style, size);
        let default_thumb = colors_for(computed).1;
        Self {
            size,
            thumb_size: if hover.is_some() {
                style.hover_thumb_size.or(resting)
            } else {
                resting
            },
            thumb_inset,
            track_inset: style.track_inset.or(0.0),
            thumb_min_length: style.thumb_min_length.or(MIN_THUMB),
            buttons,
            icons: button::icons(style, axis, buttons.as_ref(), hover, default_thumb),
        }
    }
}

/// What a pointer is doing to one box's bars, which is what draws one of them
/// hovered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarHover {
    /// The axis of the bar the pointer is on or is holding.
    pub axis: usize,
    /// The button of it the pointer is on: `0` at the start of the bar, `1` at
    /// its end.
    pub button: Option<usize>,
    /// The button of it the pointer is holding down.
    pub pressed: Option<usize>,
}

/// The part of a bar a point landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The thumb, which a press takes hold of.
    Thumb,
    /// The track beside it, which a press pages along or drags.
    Track,
    /// A button, `0` at the start of the bar and `1` at its end, which a click
    /// steps toward.
    Button(usize),
}

/// The bar a point landed on, and what part of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarHit {
    pub node: u32,
    pub axis: usize,
    pub part: Part,
    pub bar: Scrollbar,
}

impl BarHit {
    /// What a pointer on this part of the bar, holding nothing, does to it.
    pub fn hover(&self) -> BarHover {
        BarHover {
            axis: self.axis,
            button: match self.part {
                Part::Button(end) => Some(end),
                Part::Thumb | Part::Track => None,
            },
            pressed: None,
        }
    }
}

/// Whether `axis` shows a bar at all.
fn shows(area: &ScrollArea, visibility: ScrollbarVisibility, axis: usize) -> bool {
    let scrolls = [area.axes.x.scrolls(), area.axes.y.scrolls()][axis];
    match visibility {
        ScrollbarVisibility::Hidden => false,
        ScrollbarVisibility::Always => scrolls,
        ScrollbarVisibility::Auto => scrolls && area.limit()[axis] > 0.0,
    }
}

/// Which bars the box styled by `style` shows. A box `visibility` hides draws
/// nothing, and `scrollbar-width: none` suppresses scrollbars without disabling
/// scrolling.
fn visibility(style: &ComputedStyle) -> ScrollbarVisibility {
    if style.visibility == Visibility::Hidden || style.scrollbar_width == ScrollbarWidth::None {
        ScrollbarVisibility::Hidden
    } else {
        style.scrollbar_visibility
    }
}

/// The bars `area` shows inside the `border_box` of a box styled by `style`,
/// by axis, drawn as `hover` says, each at the look `shown` has it at or else
/// at the look its state asks for.
///
/// A box showing both keeps them out of each other's way: each track stops one
/// bar's depth short of the corner they would otherwise share.
fn bars_at(
    area: &ScrollArea,
    style: &ComputedStyle,
    hover: Option<BarHover>,
    shown: [Option<Pose>; 2],
    border_box: [f32; 4],
) -> [Option<Scrollbar>; 2] {
    let visibility = visibility(style);
    let shows = AXES.map(|axis| shows(area, visibility, axis));
    AXES.map(|axis| {
        let look = Look::of(style, axis, hover);
        let corner = if shows[1 - axis] { look.size } else { 0.0 };
        shows[axis].then(|| bar(area, axis, border_box, corner, look, shown[axis]))
    })
}

fn effective_border_box(view: ScrollView<'_>, node: u32, area: &ScrollArea, border_box: [f32; 4]) -> [f32; 4] {
    if node == view.dom.root() && view.layout_tree.viewport_size().is_some() {
        [0.0, 0.0, area.viewport[0], area.viewport[1]]
    } else {
        border_box
    }
}

/// The bars `node` shows over `area` inside its `border_box`, as a pointer and
/// its easing have them now.
fn bars(view: ScrollView<'_>, node: u32, area: &ScrollArea, border_box: [f32; 4]) -> [Option<Scrollbar>; 2] {
    let mounted = &view.dom.nodes[node as usize];
    let shown = mounted.scrollbar_motion.as_deref().map_or([None; 2], |motions| {
        motions.map(|motion| motion.map(|motion| motion.shown()))
    });
    let border_box = effective_border_box(view, node, area, border_box);
    bars_at(area, view.dom.style(node), mounted.scrollbar_hover, shown, border_box)
}

/// The look each of `node`'s bars is headed for, by axis, where it shows one.
fn targets(view: ScrollView<'_>, node: u32) -> [Option<Pose>; 2] {
    let style = view.dom.style(node);
    let overflow = style.overflow();
    if style.display == Display::None || (!overflow.x.scrolls() && !overflow.y.scrolls()) {
        return [None; 2];
    }
    let Some(area) = area(view, node) else {
        return [None; 2];
    };
    let Some(coordinates) = absolute_node_coordinates(view.dom, view.layout_tree, view.inline_layout, node) else {
        return [None; 2];
    };
    let layout = coordinates.border_box;
    let border_box = effective_border_box(view, node, &area, [0.0, 0.0, layout.width, layout.height]);
    bars_at(
        &area,
        style,
        view.dom.nodes[node as usize].scrollbar_hover,
        [None; 2],
        border_box,
    )
    .map(|bar| bar.map(|bar| bar.target))
}

/// One axis's bar, with `corner` taken off the far end of its track for the
/// other axis's bar, drawn at `shown` or else at the look its state asks for.
fn bar(
    area: &ScrollArea,
    axis: usize,
    border_box: [f32; 4],
    corner: f32,
    look: Look,
    shown: Option<Pose>,
) -> Scrollbar {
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
    let target = Pose {
        breadth: look.thumb_size,
        length: (room * visible).max(look.thumb_min_length.min(length)),
        icons: look.icons,
    };
    let pose = shown.unwrap_or(target);
    let limit = area.limit()[axis];
    // The thumb is placed by the length it is drawn at, so one easing to a
    // new length still runs from one end of the track to the other.
    let travel = [track[axis] + look.track_inset, (room - pose.length).max(0.0)];
    let along = if limit > 0.0 {
        travel[1] * (area.offset[axis] / limit).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut thumb = [0.0f32; 4];
    thumb[axis] = travel[0] + along;
    thumb[cross] = far - look.thumb_inset - pose.breadth;
    thumb[2 + axis] = pose.length;
    thumb[2 + cross] = pose.breadth;
    Scrollbar {
        track,
        thumb,
        travel,
        buttons: look.buttons.map(|buttons| (buttons, buttons.rects(axis, track))),
        target,
        pose,
    }
}

/// Draw the bar of the box `hovered.0` as `hovered.1` says and every other bar
/// at rest, repainting each box whose bar changed.
pub fn hover(state: &mut MountedUiInstance, hovered: Option<(u32, BarHover)>) {
    if state.scrollbar_hover == hovered {
        return;
    }
    for (node, _) in [state.scrollbar_hover, hovered].into_iter().flatten() {
        if let Some(mounted) = state.nodes.get_mut(node as usize) {
            mounted.scrollbar_hover = None;
            mounted.dirty.insert(DirtyFlags::PAINT_DIRTY);
        }
    }
    if let Some((node, hover)) = hovered
        && let Some(mounted) = state.nodes.get_mut(node as usize)
    {
        mounted.scrollbar_hover = Some(hover);
    }
    state.scrollbar_hover = hovered;
}

/// Whether `rect` covers `point`.
fn covers(rect: [f32; 4], point: [f32; 2]) -> bool {
    point[0] >= rect[0] && point[0] <= rect[0] + rect[2] && point[1] >= rect[1] && point[1] <= rect[1] + rect[3]
}

/// The bar under `point`, or `None` where the point is on no bar.
///
/// A bar is drawn after everything its owner contains, so where bars overlap
/// the one belonging to the outermost box is the one on top -- and the one a
/// pointer meets. The walk therefore takes the last match in paint order.
pub fn hit(view: ScrollView<'_>, root: u32, point: [f32; 2]) -> Option<BarHit> {
    let mut found = None;
    walk(view, root, ChildSpace::root(), point, &mut found);
    found
}

fn walk(view: ScrollView<'_>, idx: u32, space: ChildSpace, point: [f32; 2], found: &mut Option<BarHit>) {
    let style = view.dom.style(idx);
    if style.display == Display::None {
        return;
    }
    let Some(coordinates) = node_coordinates(view.dom, view.layout_tree, view.inline_layout, idx, space) else {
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
    let bars = bars(view, idx, &area, [layout.x, layout.y, layout.width, layout.height]);
    for (axis, bar) in bars.iter().enumerate() {
        let Some(bar) = *bar else { continue };
        if !covers(bar.track, point) {
            continue;
        }
        // A button stands over whatever of the track it covers. The thumb is
        // taken hold of anywhere across the bar, however thin it is drawn.
        let along = point[axis] - bar.thumb[axis];
        let button = bar
            .buttons
            .and_then(|(_, rects)| (0..2).find(|&end| covers(rects[end], point)));
        let part = if let Some(end) = button {
            Part::Button(end)
        } else if (0.0..=bar.thumb[2 + axis]).contains(&along) {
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

/// One thing a bar paints: a rectangle, or one vertex of a button's shape.
pub enum BarPaint {
    Rect(UiRectInstance),
    Path(UiPathVertex),
}

/// Hand everything `node`'s bars paint to `push`: each bar's track, then its
/// thumb, then, while it is hovered, its buttons over both.
///
/// Nothing here is cached: the geometry cache is keyed by node index and a bar
/// has none, so a bar is derived again every time its owner is drawn. Its
/// owner is repainted whenever it scrolls, which is exactly when a thumb
/// moves, whenever its bar is hovered or left, and whenever easing moves it.
pub fn paint(view: ScrollView<'_>, node: u32, border_box: [f32; 4], mut push: impl FnMut(BarPaint)) {
    let style = view.dom.style(node);
    let overflow = style.overflow();
    if !overflow.x.scrolls() && !overflow.y.scrolls() {
        return;
    }
    let Some(area) = area(view, node) else {
        return;
    };
    let hovered = view.dom.nodes[node as usize].scrollbar_hover.map(|hover| hover.axis);
    let look = &style.scrollbar;
    let radius = look.radius.or(0.0);
    let (default_track, default_thumb) = colors_for(style);
    let resting = fill(look.track_color, default_track);
    for (axis, bar) in bars(view, node, &area, border_box).into_iter().enumerate() {
        let Some(bar) = bar else { continue };
        let track = if hovered == Some(axis) {
            fill(look.hover_track_color, resting)
        } else {
            resting
        };
        push_rect(&mut push, bar.track, track, radius);
        push_rect(&mut push, bar.thumb, fill(look.thumb_color, default_thumb), radius);
        if let Some((buttons, rects)) = bar.buttons.filter(|_| hovered == Some(axis)) {
            button::paint(axis, &buttons, rects, bar.pose.icons, &mut push);
        }
    }
}

/// Default `[track, thumb]` linear fills resolved from CSS `scrollbar-color`.
fn colors_for(style: &ComputedStyle) -> ([f32; 4], [f32; 4]) {
    match style.scrollbar_color {
        ScrollbarColors::Auto => (TRACK_FILL, THUMB_FILL),
        ScrollbarColors::Custom { thumb, track } => (
            crate::systems::geometry::linear_rgba(track, 1.0),
            crate::systems::geometry::linear_rgba(thumb, 1.0),
        ),
    }
}

/// The linear fill `color` paints, with `auto` painting `fallback`.
fn fill(color: AutoColor, fallback: [f32; 4]) -> [f32; 4] {
    color
        .authored()
        .map_or(fallback, |color| crate::systems::geometry::linear_rgba(color, 1.0))
}

/// Hand `rect` to `push` filled with `color`, its corners rounded by `radius`
/// held to half its depth. A rectangle that would paint nothing is not drawn.
fn push_rect(push: &mut impl FnMut(BarPaint), rect: [f32; 4], color: [f32; 4], radius: f32) {
    if color[3] <= 0.0 || rect[2] <= 0.0 || rect[3] <= 0.0 {
        return;
    }
    let radius = radius.min(rect[2].min(rect[3]) / 2.0);
    let (position, size) = ([rect[0], rect[1]], [rect[2], rect[3]]);
    push(BarPaint::Rect(if radius > 0.0 {
        UiRectInstance::fill(position, size, color, [radius; 4])
    } else {
        UiRectInstance::solid(position, size, color)
    }));
}
