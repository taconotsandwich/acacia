use super::*;

/// How the marks of a broken outline are measured, in multiples of the stroke's
/// own thickness: `mark` of every `period` steps takes ink.
///
/// The numbers are the ones a broken text-decoration rule uses, so a dotted
/// outline and a dotted underline read as the same pattern at the same size.
struct Pattern {
    mark: usize,
    period: usize,
}

/// Push the rects one element's outline paints.
///
/// The outline is a ring around the border box: `outline-offset` beyond it,
/// `outline-width` thick, following the same corner contour the box does. It is
/// drawn outside the box and never inside it, so nothing about it reaches
/// layout: a focus ring appears and disappears without moving anything on the
/// page, which is the whole difference between an outline and a border.
///
/// `corner_radii` are the box's own constrained radii; the outline grows them
/// by how far outside the box it sits, and a square box keeps square corners.
pub(super) fn push_outline(
    style: &ComputedStyle,
    layout: &acacia_ui_layout::LayoutResult,
    opacity: f32,
    corner_radii: [f32; 4],
    out: &mut Vec<UiRectInstance>,
) {
    let thickness = style.outline_width;
    if !style.outline_style.draws() || thickness <= 0.0 {
        return;
    }
    let color = style.outline_color.resolve(style.color);
    let rgba = [color.r, color.g, color.b, color.a * opacity];
    if rgba[3] <= 0.0 {
        return;
    }

    // How far the outline's outer edge lies beyond the border box: the offset it
    // was given, plus its own thickness, because the offset is where its inner
    // edge goes.
    let inflate = style.outline_offset + thickness;
    let size = [layout.width + 2.0 * inflate, layout.height + 2.0 * inflate];
    if size[0] <= 0.0 || size[1] <= 0.0 {
        return;
    }
    let origin = [layout.x - inflate, layout.y - inflate];
    // A square corner stays square however far out the outline sits; a rounded
    // one keeps its curve, widened by the same distance, so the ring stays a
    // constant distance from the box all the way round.
    let radii = constrain_corner_radii(
        corner_radii.map(|r| if r > 0.0 { r + inflate } else { 0.0 }),
        size[0],
        size[1],
    );

    let pattern = match style.outline_style {
        OutlineStyle::None => return,
        OutlineStyle::Solid => {
            out.push(UiRectInstance::border_ring(
                origin,
                size,
                rgba,
                radii,
                [thickness; 4],
            ));
            return;
        }
        OutlineStyle::Dotted => Pattern { mark: 1, period: 2 },
        OutlineStyle::Dashed => Pattern { mark: 3, period: 5 },
    };
    push_marks(out, origin, size, radii, thickness, rgba, pattern);
}

/// Push the marks of a broken outline: squares of the stroke's own thickness,
/// stepped along the middle of the ring so a mark bends round a rounded corner
/// instead of stopping at it.
///
/// The step is the thickness but never under a pixel, so a hairline outline
/// still reads as a pattern rather than as a row of touching marks, and the
/// step is stretched to whatever divides the contour evenly, so the pattern
/// closes on itself instead of leaving a short mark where it began.
fn push_marks(
    out: &mut Vec<UiRectInstance>,
    origin: [f32; 2],
    size: [f32; 2],
    radii: [f32; 4],
    thickness: f32,
    rgba: [f32; 4],
    pattern: Pattern,
) {
    // The ring's middle: the outer contour pulled in by half the thickness.
    let half = thickness / 2.0;
    let middle = [size[0] - thickness, size[1] - thickness];
    if middle[0] <= 0.0 || middle[1] <= 0.0 {
        // A ring thicker than the box it rings has no middle to walk, and a
        // pattern would have nothing to break up: it is a filled area either
        // way, so it is drawn as one.
        out.push(UiRectInstance::border_ring(
            origin,
            size,
            rgba,
            radii,
            [thickness; 4],
        ));
        return;
    }
    let segments = contour(
        [origin[0] + half, origin[1] + half],
        middle,
        radii.map(|r| (r - half).max(0.0)),
    );
    let total: f32 = segments.iter().map(Segment::length).sum();
    let unit = thickness.max(1.0);
    let steps = (total / unit).round().max(pattern.period as f32) as usize;
    let step = total / steps as f32;
    for index in 0..steps {
        if index % pattern.period >= pattern.mark {
            continue;
        }
        let [x, y] = point_at(&segments, (index as f32 + 0.5) * step);
        out.push(UiRectInstance::solid(
            [x - half, y - half],
            [thickness, thickness],
            rgba,
        ));
    }
}

/// One run of a rounded rectangle's contour.
enum Segment {
    /// A straight edge.
    Line { from: [f32; 2], to: [f32; 2] },
    /// A quarter turn, swept from `start` radians through a right angle.
    Arc {
        centre: [f32; 2],
        radius: f32,
        start: f32,
    },
}

impl Segment {
    fn length(&self) -> f32 {
        match self {
            Self::Line { from, to } => (to[0] - from[0]).hypot(to[1] - from[1]),
            Self::Arc { radius, .. } => radius * std::f32::consts::FRAC_PI_2,
        }
    }

    /// The point `distance` along this run.
    fn point_at(&self, distance: f32) -> [f32; 2] {
        match self {
            Self::Line { from, to } => {
                let travelled = (distance / self.length().max(f32::EPSILON)).clamp(0.0, 1.0);
                [
                    from[0] + (to[0] - from[0]) * travelled,
                    from[1] + (to[1] - from[1]) * travelled,
                ]
            }
            Self::Arc {
                centre,
                radius,
                start,
            } => {
                let angle = start + distance / radius.max(f32::EPSILON);
                [
                    centre[0] + radius * angle.cos(),
                    centre[1] + radius * angle.sin(),
                ]
            }
        }
    }
}

/// The contour of a rounded rectangle, clockwise from where its top-left corner
/// meets the top edge: four edges and the four quarter turns between them.
///
/// `radii` is `[top_left, top_right, bottom_right, bottom_left]`, already
/// constrained to the rectangle, and a zero radius simply makes its turn a
/// point, which is what a square corner is.
fn contour(origin: [f32; 2], size: [f32; 2], radii: [f32; 4]) -> [Segment; 8] {
    let [x, y] = origin;
    let [w, h] = size;
    let [tl, tr, br, bl] = radii;
    let right_angle = std::f32::consts::FRAC_PI_2;
    [
        Segment::Line {
            from: [x + tl, y],
            to: [x + w - tr, y],
        },
        Segment::Arc {
            centre: [x + w - tr, y + tr],
            radius: tr,
            start: -right_angle,
        },
        Segment::Line {
            from: [x + w, y + tr],
            to: [x + w, y + h - br],
        },
        Segment::Arc {
            centre: [x + w - br, y + h - br],
            radius: br,
            start: 0.0,
        },
        Segment::Line {
            from: [x + w - br, y + h],
            to: [x + bl, y + h],
        },
        Segment::Arc {
            centre: [x + bl, y + h - bl],
            radius: bl,
            start: right_angle,
        },
        Segment::Line {
            from: [x, y + h - bl],
            to: [x, y + tl],
        },
        Segment::Arc {
            centre: [x + tl, y + tl],
            radius: tl,
            start: 2.0 * right_angle,
        },
    ]
}

/// The point `distance` clockwise along `segments` from where they start.
fn point_at(segments: &[Segment], distance: f32) -> [f32; 2] {
    let mut remaining = distance;
    for segment in segments {
        let length = segment.length();
        if remaining <= length {
            return segment.point_at(remaining);
        }
        remaining -= length;
    }
    // Past the end: the contour is closed, so that is where it began.
    segments[0].point_at(0.0)
}
