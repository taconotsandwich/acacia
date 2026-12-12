//! The buttons at either end of a bar.
//!
//! A bar whose `::-acacia-scrollbar-button` part is styled (and not `display: none`)
//! places one button at each end pointing toward the end it steps to. Each
//! triangle is drawn as the hull of three circles: one at each corner of its
//! base (`border-radius`) and one at its tip (`-acacia-scrollbar-glyph-radius`).

use acacia_ui_paint::UiPathVertex;
use acacia_ui_style::{ComputedStyle, Display, PseudoElement, PseudoState, Visibility};

use super::motion::{Icon, IconTransitions, part_motion};
use super::{BarHover, BarPaint, Part, ScrollView, corner_radii, push_rect, px_auto, px_len, scale_alpha};

/// The lengths of a bar's buttons, read from its `::-acacia-scrollbar-button` style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Buttons {
    /// How wide a button is across the bar.
    breadth: f32,
    /// How long it is along the bar.
    length: f32,
    /// How far in from the start and end of the track each button sits.
    inset_start: f32,
    inset_end: f32,
    /// How round the corners of its base are.
    radius: f32,
    /// How round its tip is.
    tip_radius: f32,
    /// Background corner radii `[tl, tr, br, bl]`.
    bg_radii: [f32; 4],
}

impl Buttons {
    /// The buttons a bar `size` deep along `axis` has from `view`, or `None`
    /// where `::-acacia-scrollbar-button` is unstyled or `display: none`.
    pub fn of(view: ScrollView<'_>, node: u32, axis: usize, size: f32) -> Option<Self> {
        let style = view
            .dom
            .parts
            .get_in_state(node, PseudoElement::ScrollbarButton, PseudoState::empty())?;
        if style.display == Display::None {
            return None;
        }
        let (breadth, length, inset_start, inset_end) = if axis == 1 {
            let breadth = px_auto(style.width).unwrap_or(size / 2.0).max(0.0);
            let length = px_auto(style.height).unwrap_or(breadth * 0.75).max(0.0);
            let fallback_inset = (size - breadth) / 2.0;
            (
                breadth,
                length,
                px_auto(style.margin.top).unwrap_or(fallback_inset),
                px_auto(style.margin.bottom).unwrap_or(fallback_inset),
            )
        } else {
            let breadth = px_auto(style.height).unwrap_or(size / 2.0).max(0.0);
            let length = px_auto(style.width).unwrap_or(breadth * 0.75).max(0.0);
            let fallback_inset = (size - breadth) / 2.0;
            (
                breadth,
                length,
                px_auto(style.margin.left).unwrap_or(fallback_inset),
                px_auto(style.margin.right).unwrap_or(fallback_inset),
            )
        };
        let radius = px_len(&style.border_radius.top_left, breadth.min(length));
        let tip_radius = style.acacia_scrollbar_glyph_radius.or(radius);
        let natural = if axis == 1 {
            [breadth, length]
        } else {
            [length, breadth]
        };
        Some(Self {
            breadth,
            length,
            inset_start,
            inset_end,
            radius,
            tip_radius,
            bg_radii: corner_radii(Some(&style.border_radius), natural),
        })
    }

    /// How wide and how tall either button of a bar along `axis` is.
    fn natural(&self, axis: usize) -> [f32; 2] {
        if axis == 1 {
            [self.breadth, self.length]
        } else {
            [self.length, self.breadth]
        }
    }

    /// The boxes the two buttons of a bar along `axis` take in its `track`,
    /// start then end, each centred across it.
    pub fn rects(&self, axis: usize, track: [f32; 4]) -> [[f32; 4]; 2] {
        let cross = 1 - axis;
        let natural = self.natural(axis);
        let starts = [
            track[axis] + self.inset_start,
            track[axis] + track[2 + axis] - self.inset_end - self.length,
        ];
        starts.map(|start| {
            let mut rect = [0.0f32; 4];
            rect[axis] = start;
            rect[cross] = track[cross] + (track[2 + cross] - self.breadth) / 2.0;
            rect[2] = natural[0];
            rect[3] = natural[1];
            rect
        })
    }
}

/// Pseudo-state for button `end` on the bar described by `hover`.
pub(super) fn button_state(hover: Option<BarHover>, end: usize) -> PseudoState {
    let Some(hover) = hover else {
        return PseudoState::empty();
    };
    let mut state = PseudoState::empty();
    if hover.part == Part::Button(end) {
        state |= PseudoState::HOVER;
    }
    if hover.pressed == Some(Part::Button(end)) {
        state |= PseudoState::HOVER | PseudoState::ACTIVE;
    }
    state
}

fn button_part_style<'a>(view: ScrollView<'a>, node: u32, state: PseudoState) -> Option<&'a ComputedStyle> {
    view.dom.parts.get_in_state(node, PseudoElement::ScrollbarButton, state)
}

/// How the two buttons of the bar along `axis` are drawn, start then end, and
/// their transitions.
pub fn icons(
    view: ScrollView<'_>,
    node: u32,
    axis: usize,
    buttons: Option<&Buttons>,
    hover: Option<BarHover>,
) -> ([Icon; 2], [IconTransitions; 2]) {
    let Some(buttons) = buttons else {
        return ([Icon::default(); 2], [IconTransitions::default(); 2]);
    };
    let natural = buttons.natural(axis);
    let mut out_icons = [Icon::default(); 2];
    let mut out_transitions = [IconTransitions::default(); 2];
    for end in [0, 1] {
        let state = button_state(hover, end);
        let Some(style) = button_part_style(view, node, state) else {
            continue;
        };
        let visible = style.display != Display::None && style.visibility == Visibility::Visible && style.opacity > 0.0;
        let color = if visible {
            scale_alpha(crate::systems::geometry::linear_rgba(style.color, 1.0), style.opacity)
        } else {
            [0.0; 4]
        };
        let bg_color = if visible {
            scale_alpha(
                crate::systems::geometry::linear_rgba(style.background_color, 1.0),
                style.opacity,
            )
        } else {
            [0.0; 4]
        };
        let w_raw = px_auto(style.width).unwrap_or(natural[0]).max(0.0);
        let h_raw = px_auto(style.height).unwrap_or(natural[1]).max(0.0);
        let pad_x = px_len(&style.padding.left, w_raw) + px_len(&style.padding.right, w_raw);
        let pad_y = px_len(&style.padding.top, h_raw) + px_len(&style.padding.bottom, h_raw);
        out_icons[end] = Icon {
            color,
            bg_color,
            size: [(w_raw - pad_x).max(0.0), (h_raw - pad_y).max(0.0)],
        };
        out_transitions[end] = IconTransitions {
            color: part_motion(Some(style), &["color"]),
            bg_color: part_motion(Some(style), &["background-color"]),
            width: part_motion(Some(style), &["width", "padding-left", "padding-right"]),
            height: part_motion(Some(style), &["height", "padding-top", "padding-bottom"]),
        };
    }
    (out_icons, out_transitions)
}

/// Hand `push` the background and glyph shapes of the two buttons in `rects` of
/// the bar along `axis`, each drawn as its `icons` entry says, centred in its box.
pub fn paint(axis: usize, buttons: &Buttons, rects: [[f32; 4]; 2], icons: [Icon; 2], push: &mut impl FnMut(BarPaint)) {
    let natural = buttons.natural(axis);
    if natural[0] <= 0.0 || natural[1] <= 0.0 {
        return;
    }
    let (length, breadth) = (buttons.length, buttons.breadth);
    let round = (breadth / 2.0).min(length / 2.0);
    let radius = buttons.radius.min(round);
    let tip = buttons.tip_radius.min(round);
    let corners = [
        (radius, radius),
        (radius, breadth - radius),
        (length - tip, breadth / 2.0),
    ];
    let radii = [radius, radius, tip];
    for (end, (rect, icon)) in rects.into_iter().zip(icons).enumerate() {
        push_rect(push, rect, icon.bg_color, buttons.bg_radii);
        if icon.color[3] <= 0.0 || icon.size[0] <= 0.0 || icon.size[1] <= 0.0 {
            continue;
        }
        let scale = [icon.size[0] / natural[0], icon.size[1] / natural[1]];
        let origin = [
            rect[0] + (natural[0] - icon.size[0]) / 2.0,
            rect[1] + (natural[1] - icon.size[1]) / 2.0,
        ];
        let circles: [([f32; 2], f32); 3] = std::array::from_fn(|corner| {
            let (along, across) = corners[corner];
            let along = if end == 0 { length - along } else { along };
            let local = if axis == 1 { [across, along] } else { [along, across] };
            (
                [origin[0] + local[0] * scale[0], origin[1] + local[1] * scale[1]],
                radii[corner] * scale[0].min(scale[1]),
            )
        });
        rounded_triangle(circles, icon.color, push);
    }
}

/// Hand `push` the triangles that fill the hull of three `circles`, each a
/// centre and a radius, in `color`.
fn rounded_triangle(circles: [([f32; 2], f32); 3], color: [f32; 4], push: &mut impl FnMut(BarPaint)) {
    let [a, b, c] = circles.map(|(centre, _)| centre);
    let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if cross.abs() <= f32::EPSILON {
        return;
    }
    let sign = cross.signum();
    let mut vertex = |position: [f32; 2], center: [f32; 2], radius: f32| {
        push(BarPaint::Path(UiPathVertex {
            position,
            center,
            color,
            radius,
            padding: [0.0; 3],
        }));
    };
    let reach = |centre: [f32; 2], normal: [f32; 2], distance: f32| {
        [centre[0] + normal[0] * distance, centre[1] + normal[1] * distance]
    };

    for (centre, _) in circles {
        vertex(centre, centre, 1.0);
    }

    let mut normals = [[0.0f32; 2]; 3];
    for side in 0..3 {
        let (from, from_radius) = circles[side];
        let (to, to_radius) = circles[(side + 1) % 3];
        let run = [to[0] - from[0], to[1] - from[1]];
        let span = run[0].hypot(run[1]);
        let along = [run[0] / span, run[1] / span];
        let out = [sign * along[1], -sign * along[0]];
        let lean = ((from_radius - to_radius) / span).clamp(-1.0, 1.0);
        let square = (1.0 - lean * lean).sqrt();
        let normal = [along[0] * lean + out[0] * square, along[1] * lean + out[1] * square];
        normals[side] = normal;
        let from_out = reach(from, normal, from_radius + 1.0);
        let to_out = reach(to, normal, to_radius + 1.0);
        vertex(from, from, from_radius);
        vertex(to, to, to_radius);
        vertex(to_out, to, to_radius);
        vertex(from, from, from_radius);
        vertex(to_out, to, to_radius);
        vertex(from_out, from, from_radius);
    }

    for side in 0..3 {
        let corner = (side + 1) % 3;
        let (centre, radius) = circles[corner];
        let start = normals[side][1].atan2(normals[side][0]);
        let end = normals[corner][1].atan2(normals[corner][0]);
        let sweep = ((end - start) * sign).rem_euclid(std::f32::consts::TAU);
        if sweep <= 0.0 {
            continue;
        }
        let segments = (sweep / std::f32::consts::FRAC_PI_4).ceil().max(1.0);
        let step = sweep / segments;
        let distance = (radius + 1.0) / (step / 2.0).cos();
        let ray = |turn: f32| {
            let angle = start + sign * step * turn;
            reach(centre, [angle.cos(), angle.sin()], distance)
        };
        for segment in 0..segments as usize {
            vertex(centre, centre, radius);
            vertex(ray(segment as f32), centre, radius);
            vertex(ray(segment as f32 + 1.0), centre, radius);
        }
    }
}
