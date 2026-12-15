//! The scrollbars a box that scrolls derives.
//!
//! A scrollbar is not a node. It is derived from the same [`ScrollArea`] a
//! wheel is routed against, exists only while that area says it should, and is
//! addressed by its owner and its axis rather than by any handle: nothing in
//! the document holds one, no query answers with one, and no binding or
//! extension can reach one.
//!
//! How a bar and its parts (`::-acacia-scrollbar`, `::-acacia-scrollbar-track`,
//! `::-acacia-scrollbar-thumb`, `::-acacia-scrollbar-button`,
//! `::-acacia-scrollbar-corner`) look comes from [`PartStyles`] on the mounted
//! document, with transitions driven by standard CSS `transition` declarations.

mod button;
mod hold;
mod motion;

pub use hold::{ScrollbarGrab, drag, press, release};
pub(crate) use motion::BarMotions;
pub use motion::step;

use acacia_ui_layout::{DirtyFlags, scrollbar_bar_thickness};
use acacia_ui_paint::{UIPathVertex, UIRectInstance};
use acacia_ui_style::{
    ComputedStyle, Corners, Display, LengthPercentage, LengthPercentageAuto, Overflow, PseudoElement, PseudoState,
    ScrollbarColors, ScrollbarWidth, Visibility,
};

use crate::mounted::MountedUIInstance;
use crate::systems::coordinates::{ChildSpace, absolute_node_coordinates, node_coordinates};

use super::{AXES, ScrollArea, ScrollView, area};
use button::Buttons;
use motion::{Icon, Pose, PoseTransitions, part_motion};

/// The shortest a thumb is drawn where neither `min-height` nor `min-width` is given.
const MIN_THUMB: f32 = 24.0;
/// The track's fill where no `::-acacia-scrollbar-track` rule applies and `scrollbar-color` is `auto`.
pub const TRACK_FILL: [f32; 4] = [0.0, 0.0, 0.0, 0.06];
/// The thumb's fill where no `::-acacia-scrollbar-thumb` rule sets a colour and `scrollbar-color` is `auto`.
pub const THUMB_FILL: [f32; 4] = [0.0, 0.0, 0.0, 0.35];

pub(super) fn px_auto(value: LengthPercentageAuto) -> Option<f32> {
    match value {
        LengthPercentageAuto::Px(px) => Some(px),
        _ => None,
    }
}

pub(super) fn px_len(value: &LengthPercentage, basis: f32) -> f32 {
    match value {
        LengthPercentage::Px(px) => px.max(0.0),
        LengthPercentage::Percent(p) => (p / 100.0 * basis).max(0.0),
        LengthPercentage::Calc(id) => id.evaluate(basis).max(0.0),
    }
}

pub(crate) fn corner_radii(corners: Option<&Corners<LengthPercentage>>, size: [f32; 2]) -> [f32; 4] {
    let Some(corners) = corners else {
        return [0.0; 4];
    };
    let basis = size[0].min(size[1]);
    [
        px_len(&corners.top_left, basis),
        px_len(&corners.top_right, basis),
        px_len(&corners.bottom_right, basis),
        px_len(&corners.bottom_left, basis),
    ]
}

pub(super) fn scale_alpha(mut color: [f32; 4], opacity: f32) -> [f32; 4] {
    color[3] *= opacity.clamp(0.0, 1.0);
    color
}

/// One axis's bar of one box, in canvas coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scrollbar {
    pub bar_rect: [f32; 4],
    pub track: [f32; 4],
    pub thumb: [f32; 4],
    bar_radii: [f32; 4],
    track_radii: [f32; 4],
    thumb_radii: [f32; 4],
    /// Where along the axis the thumb starts with the content at its start,
    /// and how much further it goes with the content at its end.
    travel: [f32; 2],
    /// The buttons the bar has, if styled and not `display: none`, and the box
    /// each takes, start then end.
    buttons: Option<(Buttons, [[f32; 4]; 2])>,
    /// The look the bar's state asks for.
    target: Pose,
    /// Transitions declared on the bar's part styles.
    transitions: PoseTransitions,
    /// The look it is drawn at: the target, or wherever easing has got it to.
    pose: Pose,
}

/// The lengths and colours one bar resolves from its part styles for the state it is in.
#[derive(Clone)]
struct Look {
    size: f32,
    bar_color: [f32; 4],
    bar_radius_spec: Option<Corners<LengthPercentage>>,
    track_margin: [f32; 4],
    track_inset: [f32; 2],
    track_color: [f32; 4],
    track_radius_spec: Option<Corners<LengthPercentage>>,
    thumb_size: f32,
    thumb_inset: f32,
    thumb_min_length: f32,
    thumb_color: [f32; 4],
    thumb_radius_spec: Option<Corners<LengthPercentage>>,
    buttons: Option<Buttons>,
    icons: [Icon; 2],
    transitions: PoseTransitions,
}

fn part_style<'a>(
    view: ScrollView<'a>,
    node: u32,
    slot: PseudoElement,
    hovered_on_axis: bool,
) -> Option<&'a ComputedStyle> {
    if hovered_on_axis {
        view.dom.parts.get(node, slot)
    } else {
        view.dom.parts.get_in_state(node, slot, PseudoState::empty())
    }
}

impl Look {
    /// The look of the bar along `axis`, reading part styles on `node` for the
    /// state `hover` gives `axis`.
    fn of(view: ScrollView<'_>, node: u32, owner: &ComputedStyle, axis: usize, hover: Option<BarHover>) -> Self {
        let hover = hover.filter(|hover| hover.axis == axis);
        let axis_hovered = hover.is_some();
        let bar_style = part_style(view, node, PseudoElement::Scrollbar, axis_hovered);
        let track_style = part_style(view, node, PseudoElement::ScrollbarTrack, axis_hovered);
        let thumb_style = part_style(view, node, PseudoElement::ScrollbarThumb, axis_hovered);

        let size = scrollbar_bar_thickness(owner, bar_style, axis);
        let bar_visible = bar_style
            .is_some_and(|s| s.display != Display::None && s.visibility == Visibility::Visible && s.opacity > 0.0);
        let bar_color = if bar_visible {
            bar_style.map_or([0.0; 4], |s| {
                scale_alpha(
                    crate::systems::geometry::linear_rgba(s.background_color, 1.0),
                    s.opacity,
                )
            })
        } else {
            [0.0; 4]
        };
        let bar_radius_spec = bar_style.map(|s| s.border_radius.clone());

        let track_margin = track_style.map_or([0.0; 4], |s| {
            [
                px_auto(s.margin.left).unwrap_or(0.0).max(0.0),
                px_auto(s.margin.top).unwrap_or(0.0).max(0.0),
                px_auto(s.margin.right).unwrap_or(0.0).max(0.0),
                px_auto(s.margin.bottom).unwrap_or(0.0).max(0.0),
            ]
        });
        let track_inset = track_style.map_or([0.0; 2], |s| {
            if axis == 1 {
                [px_len(&s.padding.top, size), px_len(&s.padding.bottom, size)]
            } else {
                [px_len(&s.padding.left, size), px_len(&s.padding.right, size)]
            }
        });
        let (default_track, default_thumb) = colors_for(owner);
        let track_color = match track_style {
            Some(s) if s.display != Display::None && s.visibility == Visibility::Visible && s.opacity > 0.0 => {
                scale_alpha(
                    crate::systems::geometry::linear_rgba(s.background_color, 1.0),
                    s.opacity,
                )
            }
            Some(_) => [0.0; 4],
            None if bar_color[3] > 0.0 => [0.0; 4],
            None => default_track,
        };
        let track_radius_spec = track_style.map(|s| s.border_radius.clone());

        let thumb_inset = thumb_style
            .and_then(|s| px_auto(if axis == 1 { s.margin.right } else { s.margin.bottom }))
            .unwrap_or(0.0)
            .max(0.0);
        let thumb_size = thumb_style
            .and_then(|s| {
                if axis == 1 {
                    px_auto(s.width)
                } else {
                    px_auto(s.height).or_else(|| px_auto(s.width))
                }
            })
            .unwrap_or_else(|| (size - thumb_inset).max(0.0))
            .max(0.0);
        let thumb_min_length = thumb_style
            .and_then(|s| {
                if axis == 1 {
                    px_auto(s.min_height).or_else(|| px_auto(s.height))
                } else {
                    px_auto(s.min_width).or_else(|| px_auto(s.width))
                }
            })
            .unwrap_or(MIN_THUMB)
            .max(0.0);
        let thumb_color = match thumb_style {
            Some(s) if s.display == Display::None || s.visibility != Visibility::Visible || s.opacity <= 0.0 => {
                [0.0; 4]
            }
            Some(s) => {
                let base = if s.background_color.a > 0.0 {
                    crate::systems::geometry::linear_rgba(s.background_color, 1.0)
                } else {
                    default_thumb
                };
                scale_alpha(base, s.opacity)
            }
            None => default_thumb,
        };
        let thumb_radius_spec = thumb_style.map(|s| s.border_radius.clone());

        let buttons = Buttons::of(view, node, axis, size);
        let (icons, button_transitions) = button::icons(view, node, axis, buttons.as_ref(), hover);
        let breadth_props: &[&str] = if axis == 1 { &["width"] } else { &["height", "width"] };
        let length_props: &[&str] = if axis == 1 {
            &["height", "min-height"]
        } else {
            &["width", "min-width"]
        };
        let transitions = PoseTransitions {
            breadth: part_motion(thumb_style, breadth_props),
            length: part_motion(thumb_style, length_props),
            thumb_color: part_motion(thumb_style, &["background-color"]),
            track_color: part_motion(track_style, &["background-color"]),
            bar_color: part_motion(bar_style, &["background-color"]),
            buttons: button_transitions,
        };
        Self {
            size,
            bar_color,
            bar_radius_spec,
            track_margin,
            track_inset,
            track_color,
            track_radius_spec,
            thumb_size,
            thumb_inset,
            thumb_min_length,
            thumb_color,
            thumb_radius_spec,
            buttons,
            icons,
            transitions,
        }
    }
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
            part: self.part,
            pressed: None,
        }
    }
}

/// Whether `axis` shows a bar at all. `overflow: scroll` always shows its bar
/// unless hidden by `visibility: hidden`, `scrollbar-width: none`, or
/// `::-acacia-scrollbar { display: none }`; `overflow: auto` shows only when
/// the axis overflows.
fn shows(area: &ScrollArea, owner: &ComputedStyle, bar_style: Option<&ComputedStyle>, axis: usize) -> bool {
    if owner.visibility != Visibility::Visible
        || owner.scrollbar_width == ScrollbarWidth::None
        || bar_style.is_some_and(|s| s.display == Display::None)
    {
        return false;
    }
    match [area.axes.x, area.axes.y][axis] {
        Overflow::Scroll => true,
        Overflow::Auto => area.limit()[axis] > 0.0,
        Overflow::Visible | Overflow::Hidden | Overflow::Clip => false,
    }
}

/// The bars `area` shows inside the `border_box` of `node` styled by `owner`,
/// by axis, drawn as `hover` says, each at the look `shown` has it at or else
/// at the look its state asks for.
fn bars_at(
    view: ScrollView<'_>,
    node: u32,
    area: &ScrollArea,
    owner: &ComputedStyle,
    hover: Option<BarHover>,
    shown: [Option<Pose>; 2],
    border_box: [f32; 4],
) -> [Option<Scrollbar>; 2] {
    let looks = AXES.map(|axis| Look::of(view, node, owner, axis, hover));
    let shows = AXES.map(|axis| {
        let axis_hovered = hover.is_some_and(|h| h.axis == axis);
        let bar_style = part_style(view, node, PseudoElement::Scrollbar, axis_hovered);
        shows(area, owner, bar_style, axis) && looks[axis].size > 0.0
    });
    AXES.map(|axis| {
        let corner = if shows[1 - axis] { looks[1 - axis].size } else { 0.0 };
        shows[axis].then(|| bar(area, axis, border_box, corner, &looks[axis], shown[axis]))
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
    let Some(live) = view.dom.live_node(node) else {
        return [None; 2];
    };
    let mounted = live.state();
    let shown = mounted.scrollbar_motion.as_deref().map_or([None; 2], |motions| {
        motions.map(|motion| motion.map(|motion| motion.shown()))
    });
    let border_box = effective_border_box(view, node, area, border_box);
    bars_at(
        view,
        node,
        area,
        live.style(),
        mounted.scrollbar_hover,
        shown,
        border_box,
    )
}

/// The look each of `node`'s bars is headed for, by axis, where it shows one.
fn targets(view: ScrollView<'_>, node: u32) -> [Option<(Pose, PoseTransitions)>; 2] {
    let Some(live) = view.dom.live_node(node) else {
        return [None; 2];
    };
    let style = live.style();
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
        view,
        node,
        &area,
        style,
        live.state().scrollbar_hover,
        [None; 2],
        border_box,
    )
    .map(|bar| bar.map(|bar| (bar.target, bar.transitions)))
}

/// One axis's bar, with `corner` taken off the far end of its track for the
/// other axis's bar, drawn at `shown` or else at the look its state asks for.
fn bar(
    area: &ScrollArea,
    axis: usize,
    border_box: [f32; 4],
    corner: f32,
    look: &Look,
    shown: Option<Pose>,
) -> Scrollbar {
    let cross = 1 - axis;
    let far = border_box[cross] + border_box[2 + cross];
    let mut bar_rect = [0.0f32; 4];
    bar_rect[axis] = border_box[axis];
    bar_rect[cross] = far - look.size;
    bar_rect[2 + axis] = (border_box[2 + axis] - corner).max(0.0);
    bar_rect[2 + cross] = look.size;

    let [ml, mt, mr, mb] = look.track_margin;
    let track = [
        bar_rect[0] + ml,
        bar_rect[1] + mt,
        (bar_rect[2] - ml - mr).max(0.0),
        (bar_rect[3] - mt - mb).max(0.0),
    ];

    let length = track[2 + axis];
    let [inset_start, inset_end] = look.track_inset;
    let room = (length - inset_start - inset_end).max(0.0);
    let visible = if area.content[axis] > 0.0 {
        (area.viewport[axis] / area.content[axis]).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let target = Pose {
        breadth: look.thumb_size,
        length: (room * visible).max(look.thumb_min_length.min(room)),
        thumb_color: look.thumb_color,
        track_color: look.track_color,
        bar_color: look.bar_color,
        icons: look.icons,
    };
    let pose = shown.unwrap_or(target);
    let limit = area.limit()[axis];
    let travel = [track[axis] + inset_start, (room - pose.length).max(0.0)];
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
    let bar_radii = corner_radii(look.bar_radius_spec.as_ref(), [bar_rect[2], bar_rect[3]]);
    let track_radii = corner_radii(look.track_radius_spec.as_ref(), [track[2], track[3]]);
    let thumb_radii = corner_radii(look.thumb_radius_spec.as_ref(), [thumb[2], thumb[3]]);
    Scrollbar {
        bar_rect,
        track,
        thumb,
        bar_radii,
        track_radii,
        thumb_radii,
        travel,
        buttons: look.buttons.map(|buttons| (buttons, buttons.rects(axis, track))),
        target,
        transitions: look.transitions,
        pose,
    }
}

fn part_states_for(hover: Option<BarHover>) -> [(PseudoElement, PseudoState); 4] {
    let Some(hover) = hover else {
        return [
            (PseudoElement::Scrollbar, PseudoState::empty()),
            (PseudoElement::ScrollbarTrack, PseudoState::empty()),
            (PseudoElement::ScrollbarThumb, PseudoState::empty()),
            (PseudoElement::ScrollbarButton, PseudoState::empty()),
        ];
    };
    let active_if = |cond: bool| {
        if cond {
            PseudoState::ACTIVE
        } else {
            PseudoState::empty()
        }
    };
    let bar_state = PseudoState::HOVER | active_if(hover.pressed.is_some());
    let track_state = if hover.part == Part::Track || hover.pressed == Some(Part::Track) {
        PseudoState::HOVER | active_if(hover.pressed == Some(Part::Track))
    } else {
        PseudoState::empty()
    };
    let thumb_state = if hover.part == Part::Thumb || hover.pressed == Some(Part::Thumb) {
        PseudoState::HOVER | active_if(hover.pressed == Some(Part::Thumb))
    } else {
        PseudoState::empty()
    };
    let button_state = if matches!(hover.part, Part::Button(_)) || matches!(hover.pressed, Some(Part::Button(_))) {
        PseudoState::HOVER | active_if(matches!(hover.pressed, Some(Part::Button(_))))
    } else {
        PseudoState::empty()
    };
    [
        (PseudoElement::Scrollbar, bar_state),
        (PseudoElement::ScrollbarTrack, track_state),
        (PseudoElement::ScrollbarThumb, thumb_state),
        (PseudoElement::ScrollbarButton, button_state),
    ]
}

/// Draw the bar of the box `hovered.0` as `hovered.1` says and every other bar
/// at rest, syncing part interaction states and dirtying styles/paint as needed.
pub fn hover(state: &mut MountedUIInstance, hovered: Option<(u32, BarHover)>) {
    if state.scrollbar_hover == hovered {
        return;
    }
    let prev = state.scrollbar_hover;
    if let Some((old_node, _)) = prev {
        if let Some(mut live) = state.live_node_mut(old_node) {
            live.state_mut().scrollbar_hover = None;
            live.state_mut().dirty.insert(DirtyFlags::PAINT_DIRTY);
        }
        if hovered.is_none_or(|(new_node, _)| new_node != old_node) {
            let mut styled = false;
            for (slot, part_state) in part_states_for(None) {
                styled |= state.parts.set_state(old_node, slot, part_state);
            }
            if styled && let Some(mut live) = state.live_node_mut(old_node) {
                live.mark_dirty(DirtyFlags::STYLE_DIRTY);
            }
        }
    }
    if let Some((node, hover)) = hovered {
        if let Some(mut live) = state.live_node_mut(node) {
            live.state_mut().scrollbar_hover = Some(hover);
            live.state_mut().dirty.insert(DirtyFlags::PAINT_DIRTY);
        }
        let mut styled = false;
        for (slot, part_state) in part_states_for(Some(hover)) {
            styled |= state.parts.set_state(node, slot, part_state);
        }
        if styled && let Some(mut live) = state.live_node_mut(node) {
            live.mark_dirty(DirtyFlags::STYLE_DIRTY);
        }
    }
    state.scrollbar_hover = hovered;
}

/// Whether `rect` covers `point`.
fn covers(rect: [f32; 4], point: [f32; 2]) -> bool {
    point[0] >= rect[0] && point[0] <= rect[0] + rect[2] && point[1] >= rect[1] && point[1] <= rect[1] + rect[3]
}

/// The bar under `point`, or `None` where the point is on no bar.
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
        if !covers(bar.bar_rect, point) && !covers(bar.track, point) {
            continue;
        }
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
    Rect(UIRectInstance),
    Path(UIPathVertex),
}

/// Hand everything `node`'s bars paint to `push`: each bar's strip, track,
/// thumb, buttons, and any corner between both bars.
pub fn paint(view: ScrollView<'_>, node: u32, border_box: [f32; 4], mut push: impl FnMut(BarPaint)) {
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
    for (axis, bar) in drawn.into_iter().enumerate() {
        let Some(bar) = bar else { continue };
        push_rect(&mut push, bar.bar_rect, bar.pose.bar_color, bar.bar_radii);
        push_rect(&mut push, bar.track, bar.pose.track_color, bar.track_radii);
        push_rect(&mut push, bar.thumb, bar.pose.thumb_color, bar.thumb_radii);
        if let Some((buttons, rects)) = bar.buttons {
            button::paint(axis, &buttons, rects, bar.pose.icons, &mut push);
        }
    }
    if let [Some(h), Some(v)] = drawn
        && let Some(corner) = view.dom.parts.get(node, PseudoElement::ScrollbarCorner)
        && corner.display != Display::None
        && corner.visibility == Visibility::Visible
        && corner.opacity > 0.0
        && corner.background_color.a > 0.0
    {
        let rect = [v.bar_rect[0], h.bar_rect[1], v.bar_rect[2], h.bar_rect[3]];
        let color = scale_alpha(
            crate::systems::geometry::linear_rgba(corner.background_color, 1.0),
            corner.opacity,
        );
        let radii = corner_radii(Some(&corner.border_radius), [rect[2], rect[3]]);
        push_rect(&mut push, rect, color, radii);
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

/// Hand `rect` to `push` filled with `color` and rounded by `radii`.
pub(super) fn push_rect(push: &mut impl FnMut(BarPaint), rect: [f32; 4], color: [f32; 4], radii: [f32; 4]) {
    if color[3] <= 0.0 || rect[2] <= 0.0 || rect[3] <= 0.0 {
        return;
    }
    let cap = rect[2].min(rect[3]) / 2.0;
    let radii = radii.map(|r| r.clamp(0.0, cap));
    let (position, size) = ([rect[0], rect[1]], [rect[2], rect[3]]);
    push(BarPaint::Rect(if radii.iter().any(|&r| r > 0.0) {
        UIRectInstance::fill(position, size, color, radii)
    } else {
        UIRectInstance::solid(position, size, color)
    }));
}
