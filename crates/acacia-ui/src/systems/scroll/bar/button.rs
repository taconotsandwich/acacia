//! The buttons at either end of a bar.
//!
//! A bar whose style gives it a button shape has one at each end, pointing
//! toward the end it steps to. Each is drawn only while its bar is hovered,
//! over the track and the thumb, but is there to be pressed whether it is drawn
//! or not. Its shape is a triangle with rounded corners, painted as the hull of
//! three circles: one at each corner of its base and one at its tip.

use acacia_ui_paint::UiPathVertex;
use acacia_ui_style::{ScrollbarButtonShape, ScrollbarStyle};

use super::motion::Icon;
use super::{BarHover, BarPaint, THUMB_FILL, fill};

/// The lengths of a bar's buttons, read from its owner's style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Buttons {
    /// How wide a button is across the bar.
    breadth: f32,
    /// How long it is along the bar.
    length: f32,
    /// How far in from its end of the track it sits.
    inset: f32,
    /// How round the corners of its base are.
    radius: f32,
    /// How round its tip is.
    tip_radius: f32,
}

impl Buttons {
    /// The buttons a bar `size` deep styled by `style` has, or `None` where it
    /// draws none.
    pub(super) fn of(style: &ScrollbarStyle, size: f32) -> Option<Self> {
        if style.button_shape == ScrollbarButtonShape::None {
            return None;
        }
        let breadth = style.button_breadth.or(size / 2.0);
        let length = style.button_length.or(breadth * 0.75);
        let radius = style.button_radius.or(0.0);
        Some(Self {
            breadth,
            length,
            inset: style.button_inset.or((size - breadth) / 2.0),
            radius,
            tip_radius: style.button_tip_radius.or(radius),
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
    pub(super) fn rects(&self, axis: usize, track: [f32; 4]) -> [[f32; 4]; 2] {
        let cross = 1 - axis;
        let natural = self.natural(axis);
        let starts = [
            track[axis] + self.inset,
            track[axis] + track[2 + axis] - self.inset - self.length,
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

/// How the two buttons of the bar along `axis` are drawn, start then end, as
/// `hover` has the bar: a button at rest, one the pointer is on, and one held
/// down, which shrinks to its pressed width and keeps its shape.
pub(super) fn icons(
    style: &ScrollbarStyle,
    axis: usize,
    buttons: Option<&Buttons>,
    hover: Option<BarHover>,
) -> [Icon; 2] {
    let Some(buttons) = buttons else {
        return [Icon::default(); 2];
    };
    let rest = fill(style.button_color, fill(style.thumb_color, THUMB_FILL));
    let hovered = fill(style.hover_button_color, rest);
    let active = fill(style.active_button_color, hovered);
    let natural = buttons.natural(axis);
    let width = (natural[0] - style.active_button_shrink.or(0.0)).max(0.0);
    let pressed = [
        width,
        if natural[0] > 0.0 {
            width * natural[1] / natural[0]
        } else {
            0.0
        },
    ];
    [0, 1].map(|end| match hover {
        Some(hover) if hover.pressed == Some(end) => Icon {
            color: active,
            size: pressed,
        },
        Some(hover) if hover.button == Some(end) => Icon {
            color: hovered,
            size: natural,
        },
        _ => Icon {
            color: rest,
            size: natural,
        },
    })
}

/// Hand `push` the shapes of the two buttons in `rects` of the bar along
/// `axis`, each drawn as its `icons` entry says, centred in its box.
pub(super) fn paint(
    axis: usize,
    buttons: &Buttons,
    rects: [[f32; 4]; 2],
    icons: [Icon; 2],
    push: &mut impl FnMut(BarPaint),
) {
    let natural = buttons.natural(axis);
    if natural[0] <= 0.0 || natural[1] <= 0.0 {
        return;
    }
    let (length, breadth) = (buttons.length, buttons.breadth);
    let round = (breadth / 2.0).min(length / 2.0);
    let radius = buttons.radius.min(round);
    let tip = buttons.tip_radius.min(round);
    // In a button's own terms: how far along the bar toward the end it points
    // at, and how far across it.
    let corners = [
        (radius, radius),
        (radius, breadth - radius),
        (length - tip, breadth / 2.0),
    ];
    let radii = [radius, radius, tip];
    for (end, (rect, icon)) in rects.into_iter().zip(icons).enumerate() {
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
            let local = if axis == 1 {
                [across, along]
            } else {
                [along, across]
            };
            (
                [
                    origin[0] + local[0] * scale[0],
                    origin[1] + local[1] * scale[1],
                ],
                radii[corner] * scale[0].min(scale[1]),
            )
        });
        rounded_triangle(circles, icon.color, push);
    }
}

/// Hand `push` the triangles that fill the hull of three `circles`, each a
/// centre and a radius, in `color`.
///
/// Every vertex carries the centre and radius of the circle it belongs to, so
/// the path shader's distance from that circle is exact: zero along the hull's
/// edge, which it anti-aliases, and negative inside. The centres' own triangle
/// lies wholly inside; a strip along each side reaches a pixel past the
/// tangent the side runs along; and a fan round each corner closes the gap
/// between the strips either side of it.
fn rounded_triangle(
    circles: [([f32; 2], f32); 3],
    color: [f32; 4],
    push: &mut impl FnMut(BarPaint),
) {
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
        [
            centre[0] + normal[0] * distance,
            centre[1] + normal[1] * distance,
        ]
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
        // The tangent both circles share leans toward the smaller one.
        let lean = ((from_radius - to_radius) / span).clamp(-1.0, 1.0);
        let square = (1.0 - lean * lean).sqrt();
        let normal = [
            along[0] * lean + out[0] * square,
            along[1] * lean + out[1] * square,
        ];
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
        // Far enough out that each segment's chord clears the circle a pixel
        // past the corner's round.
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
