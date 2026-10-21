use std::ops::Range;

use swash::scale::outline::Outline;
use swash::zeno::{Point, Vector, Verb};

/// Grow an outline and translate it by half the growth, as FreeType does.
/// Orientation sums independently closed contours: joining a dot to its stem
/// while measuring winding can reverse the sign and contract the glyph.
pub(super) fn embolden(outline: &mut Outline, strength: f32) {
    if strength == 0.0 {
        return;
    }
    let contours = contours(outline.verbs());
    let points = outline.points_mut();
    let area: f64 = contours
        .iter()
        .map(|range| signed_area(&points[range.clone()]))
        .sum();
    if area == 0.0 {
        return;
    }
    let orientation = if area < 0.0 { -1.0 } else { 1.0 };
    let radius = strength * 0.5;
    for range in contours {
        let original = points[range.clone()].to_vec();
        for (index, point) in points[range].iter_mut().enumerate() {
            let Some((incoming, before)) = neighbour(&original, index, false) else {
                continue;
            };
            let Some((outgoing, after)) = neighbour(&original, index, true) else {
                continue;
            };
            let dot = incoming.x * outgoing.x + incoming.y * outgoing.y;
            let shift = if dot > -0.9396 {
                let normal = Vector::new(
                    orientation * (incoming.y + outgoing.y),
                    -orientation * (incoming.x + outgoing.x),
                );
                let cross = orientation * (outgoing.x * incoming.y - outgoing.y * incoming.x);
                let length = before.min(after);
                let scale = if radius * cross <= length * (1.0 + dot) {
                    radius / (1.0 + dot)
                } else {
                    length / cross
                };
                normal * scale
            } else {
                Vector::ZERO
            };
            point.x += radius + shift.x;
            point.y += radius + shift.y;
        }
    }
}

fn signed_area(points: &[Point]) -> f64 {
    let Some(mut previous) = points.last() else {
        return 0.0;
    };
    let mut area = 0.0;
    for point in points {
        area += f64::from(point.y - previous.y) * f64::from(point.x + previous.x);
        previous = point;
    }
    area
}

/// Direction and distance to the next distinct point, preserving the
/// incoming edge's direction when walking backwards over repeated points.
fn neighbour(points: &[Point], index: usize, forward: bool) -> Option<(Vector, f32)> {
    for step in 1..points.len() {
        let other = if forward {
            (index + step) % points.len()
        } else {
            (index + points.len() - step) % points.len()
        };
        let edge = if forward {
            points[other] - points[index]
        } else {
            points[index] - points[other]
        };
        let length = edge.length();
        if length > 0.0 {
            return Some((edge / length, length));
        }
    }
    None
}

fn contours(verbs: &[Verb]) -> Vec<Range<usize>> {
    let mut contours = Vec::new();
    let mut start = 0;
    let mut end = 0;
    for verb in verbs {
        if matches!(verb, Verb::MoveTo | Verb::Close) && end > start {
            contours.push(start..end);
            start = end;
        }
        end += match verb {
            Verb::MoveTo | Verb::LineTo => 1,
            Verb::QuadTo => 2,
            Verb::CurveTo => 3,
            Verb::Close => 0,
        };
    }
    if end > start {
        contours.push(start..end);
    }
    contours
}
