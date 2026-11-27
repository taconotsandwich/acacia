//! Deterministic fixed-point planar polygon operations shared by navigation
//! runtimes.

use std::cmp::Ordering;

use glam::Vec2;
use i_overlay::{
    core::{fill_rule::FillRule, overlay::Overlay, overlay_rule::OverlayRule},
    i_float::int::point::IntPoint,
    i_shape::int::shape::{IntContour, IntShapes},
    mesh::int::{
        outline::offset::IntOutlineOffset,
        stroke::offset::IntStrokeOffset,
        style::{IntLineCap, IntLineJoin, IntOutlineStyle, IntStrokeStyle},
    },
};
use i_triangle::{advanced::convex::ConvexSplitStrategy, int::triangulatable::IntTriangulatable};

const BOX_CORNER_SEGMENTS: usize = 8;
const CIRCLE_SEGMENTS: usize = 16;
const GRID_SCALE: f32 = 1024.0;
const MAX_GRID_COORDINATE: i64 = 1_i64 << 50;

/// A filled polygon with a counter-clockwise outer contour and clockwise
/// contours for its holes.
#[derive(Clone, Debug, PartialEq)]
pub struct PolygonWithHoles {
    /// Counter-clockwise outer contour.
    pub outer: Vec<Vec2>,
    /// Clockwise hole contours.
    pub holes: Vec<Vec<Vec2>>,
}

impl PolygonWithHoles {
    /// Construct a polygon without holes.
    #[must_use]
    pub fn simple(outer: Vec<Vec2>) -> Self {
        Self {
            outer,
            holes: Vec::new(),
        }
    }
}

/// Union all polygon shapes.
#[must_use]
pub fn union(shapes: &[PolygonWithHoles]) -> Vec<PolygonWithHoles> {
    let shapes = to_int_shapes(shapes);
    if shapes.is_empty() {
        return Vec::new();
    }

    let mut overlay = Overlay::from_subj(&shapes);
    from_int_shapes(overlay.overlay(OverlayRule::Subject, FillRule::Positive))
}

/// Subtract `clip` from `subject`.
#[must_use]
pub fn subtract(subject: &[PolygonWithHoles], clip: &[PolygonWithHoles]) -> Vec<PolygonWithHoles> {
    boolean(subject, clip, OverlayRule::Difference)
}

/// Intersect `subject` with `clip`.
#[must_use]
pub fn intersect(subject: &[PolygonWithHoles], clip: &[PolygonWithHoles]) -> Vec<PolygonWithHoles> {
    boolean(subject, clip, OverlayRule::Intersect)
}

/// Inset polygon boundaries by `distance` using round joins.
///
/// A non-positive distance only normalizes and unions the input. Non-finite or
/// out-of-range input yields no geometry.
#[must_use]
pub fn erode(shapes: &[PolygonWithHoles], distance: f32) -> Vec<PolygonWithHoles> {
    if !distance.is_finite() {
        return Vec::new();
    }
    if distance <= 0.0 {
        return union(shapes);
    }

    let Some(distance) = grid_distance(distance) else {
        return Vec::new();
    };
    if distance == 0 {
        return union(shapes);
    }

    let shapes = to_int_shapes(shapes);
    if shapes.is_empty() {
        return Vec::new();
    }

    let style = IntOutlineStyle::new(-distance).line_join(round_join());
    if shapes.validate_outline(&style).is_err() {
        return Vec::new();
    }
    let Ok(shapes) = shapes.outline(&style) else {
        return Vec::new();
    };
    from_int_shapes(shapes)
}

/// Stroke an open polyline with round joins and caps.
#[must_use]
pub fn stroke_polyline(points: &[Vec2], half_width: f32) -> Vec<PolygonWithHoles> {
    if !half_width.is_finite() || half_width <= 0.0 {
        return Vec::new();
    }

    let Some(half_width) = grid_distance(half_width) else {
        return Vec::new();
    };
    if half_width == 0 {
        return Vec::new();
    }
    let Some(width) = half_width.checked_mul(2) else {
        return Vec::new();
    };
    let Some(points) = to_int_path(points) else {
        return Vec::new();
    };
    if points.len() < 2 {
        return Vec::new();
    }

    let style = IntStrokeStyle::new(width)
        .line_join(round_join())
        .start_cap(round_cap())
        .end_cap(round_cap());
    if points.validate_stroke(&style).is_err() {
        return Vec::new();
    }
    let Ok(shapes) = points.stroke(&style, false) else {
        return Vec::new();
    };
    from_int_shapes(shapes)
}

/// Partition polygons into counter-clockwise convex polygons with at most
/// `max_verts.max(3)` vertices each.
#[must_use]
pub fn convex_partition(shapes: &[PolygonWithHoles], max_verts: usize) -> Vec<Vec<Vec2>> {
    let shapes = to_int_shapes(&union(shapes));
    if shapes.is_empty() {
        return Vec::new();
    }

    let mut polygons: Vec<_> = shapes
        .triangulate()
        .into_delaunay()
        .to_convex_polygons_with_max_vertices(max_verts.max(3), ConvexSplitStrategy::default())
        .into_iter()
        .filter_map(|contour| normalize_int_contour(contour, true))
        .collect();
    polygons.sort_by(compare_contours);
    polygons
        .into_iter()
        .map(|contour| from_int_contour(&contour))
        .collect()
}

/// Build a CCW polygon for a rectangle with rounded corners.
#[must_use]
pub fn rounded_box_footprint(
    center: Vec2,
    half_extents: Vec2,
    rotation: f32,
    radius: f32,
) -> Vec<Vec2> {
    let half_extents = half_extents.max(Vec2::ZERO);
    let radius = radius.max(0.0);
    let (sin_rotation, cos_rotation) = rotation.sin_cos();
    let corners = [
        Vec2::new(half_extents.x, half_extents.y),
        Vec2::new(-half_extents.x, half_extents.y),
        Vec2::new(-half_extents.x, -half_extents.y),
        Vec2::new(half_extents.x, -half_extents.y),
    ];
    let normals = [
        Vec2::new(1.0, 1.0).normalize(),
        Vec2::new(-1.0, 1.0).normalize(),
        Vec2::new(-1.0, -1.0).normalize(),
        Vec2::new(1.0, -1.0).normalize(),
    ];
    let mut footprint = Vec::with_capacity(4 * (BOX_CORNER_SEGMENTS + 1));
    for (corner, normal) in corners.into_iter().zip(normals) {
        let start_angle = normal.y.atan2(normal.x) - std::f32::consts::FRAC_PI_4;
        for segment in 0..=BOX_CORNER_SEGMENTS {
            let t = segment as f32 / BOX_CORNER_SEGMENTS as f32;
            let angle = start_angle + t * std::f32::consts::FRAC_PI_2;
            let local = corner + Vec2::new(angle.cos(), angle.sin()) * radius;
            footprint.push(
                center
                    + Vec2::new(
                        cos_rotation * local.x - sin_rotation * local.y,
                        sin_rotation * local.x + cos_rotation * local.y,
                    ),
            );
        }
    }
    footprint
}

/// Build a CCW 16-gon approximating a circle.
#[must_use]
pub fn circle_footprint(center: Vec2, radius: f32) -> Vec<Vec2> {
    let radius = radius.max(0.0);
    (0..CIRCLE_SEGMENTS)
        .map(|segment| {
            let angle = segment as f32 / CIRCLE_SEGMENTS as f32 * std::f32::consts::TAU;
            center + Vec2::new(angle.cos(), angle.sin()) * radius
        })
        .collect()
}

fn boolean(
    subject: &[PolygonWithHoles],
    clip: &[PolygonWithHoles],
    rule: OverlayRule,
) -> Vec<PolygonWithHoles> {
    let subject = to_int_shapes(subject);
    if subject.is_empty() {
        return Vec::new();
    }
    let clip = to_int_shapes(clip);
    if clip.is_empty() {
        if rule == OverlayRule::Difference {
            let mut overlay = Overlay::from_subj(&subject);
            return from_int_shapes(overlay.overlay(OverlayRule::Subject, FillRule::Positive));
        }
        return Vec::new();
    }

    let mut overlay = Overlay::from_subj_and_clip(&subject, &clip);
    from_int_shapes(overlay.overlay(rule, FillRule::Positive))
}

fn round_join() -> IntLineJoin {
    IntLineJoin::Round(Default::default())
}

fn round_cap() -> IntLineCap<i64> {
    IntLineCap::Round(Default::default())
}

fn to_int_shapes(shapes: &[PolygonWithHoles]) -> IntShapes<i64> {
    shapes
        .iter()
        .filter_map(|shape| {
            let outer = to_int_contour(&shape.outer, true)?;
            let holes = shape
                .holes
                .iter()
                .filter_map(|hole| to_int_contour(hole, false));
            Some(std::iter::once(outer).chain(holes).collect())
        })
        .collect()
}

fn to_int_contour(points: &[Vec2], ccw: bool) -> Option<IntContour<i64>> {
    let contour = points
        .iter()
        .copied()
        .map(to_int_point)
        .collect::<Option<Vec<_>>>()?;
    normalize_int_contour(contour, ccw)
}

fn to_int_path(points: &[Vec2]) -> Option<IntContour<i64>> {
    let mut path = points
        .iter()
        .copied()
        .map(to_int_point)
        .collect::<Option<Vec<_>>>()?;
    path.dedup();
    Some(path)
}

fn to_int_point(point: Vec2) -> Option<IntPoint<i64>> {
    if !point.is_finite() {
        return None;
    }

    let x = (point.x * GRID_SCALE).round();
    let y = (point.y * GRID_SCALE).round();
    if !x.is_finite()
        || !y.is_finite()
        || x.abs() > MAX_GRID_COORDINATE as f32
        || y.abs() > MAX_GRID_COORDINATE as f32
    {
        return None;
    }

    Some(IntPoint::new(x as i64, y as i64))
}

fn grid_distance(distance: f32) -> Option<i64> {
    let distance = (distance * GRID_SCALE).round();
    if !distance.is_finite() || !(0.0..=MAX_GRID_COORDINATE as f32).contains(&distance) {
        return None;
    }
    Some(distance as i64)
}

fn from_int_shapes(shapes: IntShapes<i64>) -> Vec<PolygonWithHoles> {
    let mut polygons: Vec<_> = shapes
        .into_iter()
        .filter_map(|shape| {
            let mut contours = shape.into_iter();
            let outer = normalize_int_contour(contours.next()?, true)?;
            let mut holes: Vec<_> = contours
                .filter_map(|hole| normalize_int_contour(hole, false))
                .collect();
            holes.sort_by(compare_contours);
            Some((outer, holes))
        })
        .collect();
    polygons.sort_by(|left, right| compare_contours(&left.0, &right.0));
    polygons
        .into_iter()
        .map(|(outer, holes)| PolygonWithHoles {
            outer: from_int_contour(&outer),
            holes: holes
                .into_iter()
                .map(|hole| from_int_contour(&hole))
                .collect(),
        })
        .collect()
}

fn normalize_int_contour(mut contour: IntContour<i64>, ccw: bool) -> Option<IntContour<i64>> {
    contour.dedup();
    if contour.first() == contour.last() {
        contour.pop();
    }
    if contour.len() < 3 {
        return None;
    }

    let area = signed_area(&contour);
    if area == 0 {
        return None;
    }
    if (area > 0) != ccw {
        contour.reverse();
    }
    let start = contour
        .iter()
        .enumerate()
        .min_by_key(|(_, point)| (point.x, point.y))
        .map(|(index, _)| index)?;
    contour.rotate_left(start);
    Some(contour)
}

fn signed_area(contour: &[IntPoint<i64>]) -> i128 {
    contour
        .iter()
        .zip(contour.iter().cycle().skip(1))
        .take(contour.len())
        .map(|(a, b)| i128::from(a.x) * i128::from(b.y) - i128::from(b.x) * i128::from(a.y))
        .sum()
}

fn compare_contours(left: &IntContour<i64>, right: &IntContour<i64>) -> Ordering {
    left.iter()
        .map(|point| (point.x, point.y))
        .cmp(right.iter().map(|point| (point.x, point.y)))
}

fn from_int_contour(contour: &[IntPoint<i64>]) -> Vec<Vec2> {
    contour
        .iter()
        .map(|point| Vec2::new(point.x as f32 / GRID_SCALE, point.y as f32 / GRID_SCALE))
        .collect()
}

#[cfg(test)]
#[path = "tests/geometry/mod.rs"]
mod tests;
