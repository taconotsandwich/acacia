//! The scrollbars a box that scrolls derives from standard CSS properties.
//!
//! A scrollbar is not a node. It is derived from the same [`ScrollArea`] a
//! wheel is routed against, exists only while that area says it should, and is
//! addressed by its owner and its axis rather than by any handle: nothing in
//! the document holds one, no query answers with one, and no binding or
//! extension can reach one.
//!
//! Dimensions and colours come from standard CSS `scrollbar-width`,
//! `scrollbar-color`, and `scrollbar-gutter`.

mod hold;

pub use hold::{ScrollbarGrab, drag, press};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_layout::{DirtyFlags, scrollbar_bar_thickness};
use acacia_ui_paint::UIRectInstance;
use acacia_ui_style::{ComputedStyle, Display, Overflow, ScrollbarColors, ScrollbarWidth, Transform, Visibility};

use crate::components::UILayoutState;
use crate::mounted::MountedUIInstance;
use crate::systems::coordinates::{ChildSpace, node_coordinates};

use super::{AXES, ScrollArea, ScrollView, area};

/// The shortest a thumb is drawn.
const MIN_THUMB: f32 = 24.0;
/// The track's fill where `scrollbar-color` is `auto`.
pub const TRACK_FILL: [f32; 4] = [0.0, 0.0, 0.0, 0.06];
/// The thumb's fill where `scrollbar-color` is `auto`.
pub const THUMB_FILL: [f32; 4] = [0.0, 0.0, 0.0, 0.35];

/// One axis's bar of one box, in canvas coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scrollbar {
    pub bar_rect: [f32; 4],
    pub track: [f32; 4],
    pub thumb: [f32; 4],
    /// Where along the axis the thumb starts with the content at its start,
    /// and how much further it goes with the content at its end.
    travel: [f32; 2],
    track_color: [f32; 4],
    thumb_color: [f32; 4],
}

/// What a pointer is doing to one box's bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarHover {
    /// The axis of the bar the pointer is on or is holding.
    pub axis: usize,
    /// Which part of the bar is hovered or held.
    pub part: Part,
    /// Which part of the bar is held down, if any.
    pub pressed: Option<Part>,
}

/// The part of a bar a point landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The thumb, which a press takes hold of.
    Thumb,
    /// The track beside it, which a press pages along.
    Track,
}

/// The bar a point landed on, and what part of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarHit {
    pub node: Entity,
    pub axis: usize,
    pub part: Part,
    pub bar: Scrollbar,
}

impl BarHit {
    /// What a pointer on this part of the bar, holding nothing, does to it.
    pub fn hover(&self) -> BarHover {
        BarHover {
            axis: self.axis,
            part: self.part,
            pressed: None,
        }
    }
}

/// Whether `axis` shows a bar at all. `overflow: scroll` always shows its bar
/// unless hidden by `visibility: hidden` or `scrollbar-width: none`;
/// `overflow: auto` shows only when the axis overflows.
fn shows(area: &ScrollArea, owner: &ComputedStyle, axis: usize) -> bool {
    if owner.visibility != Visibility::Visible || owner.scrollbar_width == ScrollbarWidth::None {
        return false;
    }
    match [area.axes.x, area.axes.y][axis] {
        Overflow::Scroll => true,
        Overflow::Auto => area.limit()[axis] > 0.0,
        Overflow::Visible | Overflow::Hidden | Overflow::Clip => false,
    }
}

/// The bars `area` shows inside the `border_box` of `node` styled by `owner`,
/// by axis.
fn bars_at(area: &ScrollArea, owner: &ComputedStyle, border_box: [f32; 4]) -> [Option<Scrollbar>; 2] {
    let size = scrollbar_bar_thickness(owner);
    if size <= 0.0 {
        return [None; 2];
    }
    let shows = AXES.map(|axis| shows(area, owner, axis));
    let (track_color, thumb_color) = colors_for(owner);
    AXES.map(|axis| {
        let corner = if shows[1 - axis] { size } else { 0.0 };
        shows[axis].then(|| bar(area, axis, border_box, size, corner, track_color, thumb_color))
    })
}

fn effective_border_box(view: ScrollView<'_, '_>, node: Entity, area: &ScrollArea, border_box: [f32; 4]) -> [f32; 4] {
    if node == view.dom.root() && view.layout_tree.viewport_size().is_some() {
        [0.0, 0.0, area.viewport[0], area.viewport[1]]
    } else {
        border_box
    }
}

/// The bars `node` shows over `area` inside its `border_box`.
fn bars(view: ScrollView<'_, '_>, node: Entity, area: &ScrollArea, border_box: [f32; 4]) -> [Option<Scrollbar>; 2] {
    let Some(style) = view.dom.try_style(node) else {
        return [None; 2];
    };
    let border_box = effective_border_box(view, node, area, border_box);
    bars_at(area, style, border_box)
}

/// One axis's bar, with `corner` taken off the far end of its track for the
/// other axis's bar.
fn bar(
    area: &ScrollArea,
    axis: usize,
    border_box: [f32; 4],
    size: f32,
    corner: f32,
    track_color: [f32; 4],
    thumb_color: [f32; 4],
) -> Scrollbar {
    let cross = 1 - axis;
    let far = border_box[cross] + border_box[2 + cross];
    let mut bar_rect = [0.0f32; 4];
    bar_rect[axis] = border_box[axis];
    bar_rect[cross] = far - size;
    bar_rect[2 + axis] = (border_box[2 + axis] - corner).max(0.0);
    bar_rect[2 + cross] = size;

    let track = bar_rect;
    let room = track[2 + axis].max(0.0);
    let visible = if area.content[axis] > 0.0 {
        (area.viewport[axis] / area.content[axis]).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let length = (room * visible).max(MIN_THUMB.min(room));
    let limit = area.limit()[axis];
    let travel = [track[axis], (room - length).max(0.0)];
    let along = if limit > 0.0 {
        travel[1] * (area.offset[axis] / limit).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut thumb = [0.0f32; 4];
    thumb[axis] = travel[0] + along;
    thumb[cross] = far - size;
    thumb[2 + axis] = length;
    thumb[2 + cross] = size;
    Scrollbar {
        bar_rect,
        track,
        thumb,
        travel,
        track_color,
        thumb_color,
    }
}

/// The bar hover state recorded on `node`, if any.
pub fn hovered(state: &MountedUIInstance, node: Entity) -> Option<BarHover> {
    state
        .scrollbar_hover
        .and_then(|(owner, hover)| (owner == node).then_some(hover))
}

/// Record which bar of the box `hovered.0` is hovered or active and dirty its
/// paint when it changes.
pub fn hover(world: &mut World, state: &mut MountedUIInstance, hovered: Option<(Entity, BarHover)>) {
    if state.scrollbar_hover == hovered {
        return;
    }
    let prev = state.scrollbar_hover;
    if let Some((old_node, _)) = prev
        && let Some(mut layout) = world.get_component_mut::<UILayoutState>(old_node)
    {
        layout.scrollbar_hover = None;
        layout.mark_exactly(DirtyFlags::PAINT_DIRTY);
    }
    if let Some((node, hover)) = hovered
        && let Some(mut layout) = world.get_component_mut::<UILayoutState>(node)
    {
        layout.scrollbar_hover = Some(hover);
        layout.mark_exactly(DirtyFlags::PAINT_DIRTY);
    }
    state.scrollbar_hover = hovered;
}

/// Whether `rect` covers `point`.
fn covers(rect: [f32; 4], point: [f32; 2]) -> bool {
    point[0] >= rect[0] && point[0] <= rect[0] + rect[2] && point[1] >= rect[1] && point[1] <= rect[1] + rect[3]
}

/// The bar under `point`, or `None` where the point is on no bar.
pub fn hit(view: ScrollView<'_, '_>, root: Entity, point: [f32; 2]) -> Option<BarHit> {
    Scrollers::of(view, root).hit(view, point)
}

/// A box that scrolls along an axis: what takes a canvas point into its own
/// space, and its border box there.
#[derive(Clone, Copy, Debug)]
struct Scroller {
    node: Entity,
    inverse: Transform,
    border_box: [f32; 4],
}

/// The boxes under a root that scroll along an axis, each after the boxes it
/// holds, so the last one whose bar covers a point is the one drawn on top.
///
/// Most boxes of a canvas scroll along no axis, and where a box is takes a
/// walk from the root to tell, so the few that do are kept for as long as the
/// tree, the styles and the boxes they were read from stand. How far each has
/// scrolled and what its bars look like are read when a point is asked.
#[derive(Debug, Default)]
pub(crate) struct Scrollers(Vec<Scroller>);

#[cfg(test)]
thread_local! {
    /// How many times this thread walked a canvas for its scrolling boxes.
    pub(crate) static WALKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Scrollers {
    /// The scrolling boxes under `root` as its tree, styles and boxes stand.
    pub(crate) fn of(view: ScrollView<'_, '_>, root: Entity) -> Self {
        #[cfg(test)]
        WALKED.with(|walked| walked.set(walked.get() + 1));
        let mut scrollers = Vec::new();
        walk(view, root, ChildSpace::root(), &mut scrollers);
        Self(scrollers)
    }

    /// The bar under `point`, or `None` where the point is on no bar.
    pub(crate) fn hit(&self, view: ScrollView<'_, '_>, point: [f32; 2]) -> Option<BarHit> {
        let mut found = None;
        for scroller in &self.0 {
            let point = scroller.inverse.apply(point);
            let Some(area) = area(view, scroller.node) else {
                continue;
            };
            let bars = bars(view, scroller.node, &area, scroller.border_box);
            for (axis, bar) in bars.iter().enumerate() {
                let Some(bar) = *bar else { continue };
                if !covers(bar.bar_rect, point) && !covers(bar.track, point) {
                    continue;
                }
                let along = point[axis] - bar.thumb[axis];
                let part = if (0.0..=bar.thumb[2 + axis]).contains(&along) {
                    Part::Thumb
                } else {
                    Part::Track
                };
                found = Some(BarHit {
                    node: scroller.node,
                    axis,
                    part,
                    bar,
                });
            }
        }
        found
    }
}

fn walk(view: ScrollView<'_, '_>, idx: Entity, space: ChildSpace, scrollers: &mut Vec<Scroller>) {
    let style = view.dom.style(idx);
    if style.display == Display::None {
        return;
    }
    let Some(coordinates) = node_coordinates(view.dom, view.layout_tree, view.inline_layout, idx, space) else {
        return;
    };
    crate::systems::for_each_child_in_paint_order(view.dom, idx, |child| {
        walk(view, child, ChildSpace::from(coordinates), scrollers);
    });
    let overflow = style.overflow();
    if !overflow.x.scrolls() && !overflow.y.scrolls() {
        return;
    }
    let Some(inverse) = coordinates.transform.inverse() else {
        return;
    };
    let layout = coordinates.border_box;
    scrollers.push(Scroller {
        node: idx,
        inverse,
        border_box: [layout.x(), layout.y(), layout.width(), layout.height()],
    });
}

/// One thing a bar paints.
pub enum BarPaint {
    Rect(UIRectInstance),
}

/// Hand everything `node`'s bars paint to `push`: each bar's track and thumb.
pub fn paint(view: ScrollView<'_, '_>, node: Entity, border_box: [f32; 4], mut push: impl FnMut(BarPaint)) {
    let style = view.dom.style(node);
    let overflow = style.overflow();
    if !overflow.x.scrolls() && !overflow.y.scrolls() {
        return;
    }
    let Some(area) = area(view, node) else {
        return;
    };
    let effective_box = effective_border_box(view, node, &area, border_box);
    let drawn = bars(view, node, &area, effective_box);
    for bar in drawn.into_iter().flatten() {
        push_rect(&mut push, bar.track, bar.track_color);
        push_rect(&mut push, bar.thumb, bar.thumb_color);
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

/// Hand `rect` to `push` filled with `color`.
fn push_rect(push: &mut impl FnMut(BarPaint), rect: [f32; 4], color: [f32; 4]) {
    if color[3] <= 0.0 || rect[2] <= 0.0 || rect[3] <= 0.0 {
        return;
    }
    push(BarPaint::Rect(UIRectInstance::solid(
        [rect[0], rect[1]],
        [rect[2], rect[3]],
        color,
    )));
}
