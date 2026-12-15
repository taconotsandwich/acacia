use acacia_ui_api::UIFillRule;
use acacia_ui_paint::ClipShape;
use acacia_ui_style::{
    BackgroundPosition, BackgroundPositionAxis, ClipPath, ComputedStyle, Corners, LengthPercentage, ShapeRadius, Sides,
};

use super::resolve_lp;

/// The shape `style`'s `clip-path` cuts a box of `border_box` to, or `None`
/// when it cuts nothing.
///
/// What is painted and what the pointer reaches both ask this one question, so
/// a clipped box is hit exactly where it is drawn -- never where the triangles
/// some mask was built from happened to land.
///
/// Percentages resolve against the border box, which is the reference box
/// `clip-path` uses, so the shape follows the box as the box resizes.
pub fn clip_path_shape(style: &ComputedStyle, border_box: [f32; 4]) -> Option<ClipShape> {
    match &style.clip_path {
        ClipPath::None => None,
        ClipPath::Inset { insets, radii } => Some(inset_shape(insets, radii, border_box)),
        ClipPath::Circle { radius, at } => {
            let center = shape_center(*at, border_box);
            let radius = circle_radius(*radius, center, border_box);
            Some(ClipShape::Ellipse {
                center,
                radii: [radius, radius],
            })
        }
        ClipPath::Ellipse { radii, at } => {
            let center = shape_center(*at, border_box);
            Some(ClipShape::Ellipse {
                center,
                radii: ellipse_radii(*radii, center, border_box),
            })
        }
        ClipPath::Polygon { rule, points } => Some(ClipShape::Polygon {
            points: polygon_points(points, border_box),
            even_odd: *rule == UIFillRule::EvenOdd,
        }),
    }
}

/// `inset()` is the border box pulled in from each edge, so its insets read
/// against the axis they move along and cannot pull the box past itself.
fn inset_shape(
    insets: &Sides<LengthPercentage>,
    radii: &Corners<[LengthPercentage; 2]>,
    [x, y, width, height]: [f32; 4],
) -> ClipShape {
    let left = resolve_lp(&insets.left, width);
    let right = resolve_lp(&insets.right, width);
    let top = resolve_lp(&insets.top, height);
    let bottom = resolve_lp(&insets.bottom, height);
    let rect = [
        x + left,
        y + top,
        (width - left - right).max(0.0),
        (height - top - bottom).max(0.0),
    ];
    // Percentages use the reference box; overlap is constrained to the inset box.
    let radii = [radii.top_left, radii.top_right, radii.bottom_right, radii.bottom_left]
        .map(|[x, y]| [resolve_lp(&x, width), resolve_lp(&y, height)]);
    ClipShape::rounded_rect(rect, radii)
}

/// A circle reaches the same distance every way, so its keywords answer with
/// the nearest or furthest of all four sides and a length is measured against
/// the box's diagonal.
fn circle_radius(radius: ShapeRadius, center: [f32; 2], border_box: [f32; 4]) -> f32 {
    let sides = side_distances(center, border_box);
    match radius {
        ShapeRadius::ClosestSide => sides.into_iter().fold(f32::INFINITY, f32::min),
        ShapeRadius::FarthestSide => sides.into_iter().fold(f32::NEG_INFINITY, f32::max),
        ShapeRadius::Length(value) => {
            let [_, _, width, height] = border_box;
            resolve_lp(&value, ((width * width + height * height) / 2.0).sqrt())
        }
    }
    .max(0.0)
}

/// An ellipse answers per axis: each radius sees only the two sides it points
/// at, and a length is measured against that axis alone.
fn ellipse_radii(radii: [ShapeRadius; 2], center: [f32; 2], border_box: [f32; 4]) -> [f32; 2] {
    let [left, top, right, bottom] = side_distances(center, border_box);
    let [_, _, width, height] = border_box;
    let axis = |radius: ShapeRadius, near: f32, far: f32, size: f32| {
        match radius {
            ShapeRadius::ClosestSide => near.min(far),
            ShapeRadius::FarthestSide => near.max(far),
            ShapeRadius::Length(value) => resolve_lp(&value, size),
        }
        .max(0.0)
    };
    [axis(radii[0], left, right, width), axis(radii[1], top, bottom, height)]
}

/// Each authored point sits somewhere in the box: `x` across it and `y` down
/// it.
fn polygon_points(points: &[[LengthPercentage; 2]], [x, y, width, height]: [f32; 4]) -> Vec<[f32; 2]> {
    points
        .iter()
        .map(|[px, py]| [x + resolve_lp(px, width), y + resolve_lp(py, height)])
        .collect()
}

/// Map a clip shape from node-local layout coordinates into canvas space.
pub fn transform_clip_shape(shape: ClipShape, transform: acacia_ui_style::Transform) -> ClipShape {
    if transform.is_identity() {
        shape
    } else {
        shape.transformed(transform.matrix())
    }
}

/// How far the centre sits from each side, as `[left, top, right, bottom]`.
/// A centre outside the box reports a negative distance, which the keywords
/// then clamp away.
fn side_distances([cx, cy]: [f32; 2], [x, y, width, height]: [f32; 4]) -> [f32; 4] {
    [cx - x, cy - y, x + width - cx, y + height - cy]
}

fn shape_center(at: BackgroundPosition, [x, y, width, height]: [f32; 4]) -> [f32; 2] {
    [position_axis(at.x, x, width), position_axis(at.y, y, height)]
}

/// A shape's centre is placed in the box itself, so a percentage is that far
/// across the box rather than that far through whatever room is left over:
/// there is no image here to leave room for.
fn position_axis(axis: BackgroundPositionAxis, origin: f32, size: f32) -> f32 {
    match axis {
        BackgroundPositionAxis::Offset(value) | BackgroundPositionAxis::Start(value) => {
            origin + resolve_lp(&value, size)
        }
        BackgroundPositionAxis::End(value) => origin + size - resolve_lp(&value, size),
    }
}
