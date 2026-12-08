//! World-space wireframes shared by gizmo drawers and the built-in authoring
//! guides. Each shape hands its segments to `segment` in a fixed order.

use acacia_editor_protocol::viewport::ToolShape;
use glam::{Quat, Vec2, Vec3};

/// Segments drawn for each circle.
pub const CIRCLE_SEGMENTS: usize = 32;

/// A circle of `radius` around `center` in the plane facing `normal`.
/// Nothing is drawn for a zero normal.
pub fn wire_disc(center: Vec3, normal: Vec3, radius: f32, segment: &mut impl FnMut(Vec3, Vec3)) {
    let Some(normal) = normal.try_normalize() else {
        return;
    };
    let (u, v) = normal.any_orthonormal_pair();
    circle(center, u, v, radius, segment);
}

/// Three great circles of `radius` around `center`, one per world plane.
pub fn wire_sphere(center: Vec3, radius: f32, segment: &mut impl FnMut(Vec3, Vec3)) {
    wire_sphere_oriented(center, Quat::IDENTITY, radius, segment);
}

/// Three great circles of `radius` around `center`, turned by `rotation`.
pub fn wire_sphere_oriented(center: Vec3, rotation: Quat, radius: f32, segment: &mut impl FnMut(Vec3, Vec3)) {
    let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| rotation * axis);
    for (u, v) in [(x, y), (x, z), (y, z)] {
        circle(center, u, v, radius, segment);
    }
}

fn rotation_or_identity(rotation: Option<[f32; 4]>) -> Quat {
    rotation
        .map(Quat::from_array)
        .filter(|q| q.is_finite() && q.length_squared() > 0.0)
        .map_or(Quat::IDENTITY, Quat::normalize)
}

/// Emits world-space wireframe line segments for wireframe `ToolShape` variants.
pub fn tool_shape_wireframe(shape: &ToolShape, segment: &mut impl FnMut(Vec3, Vec3)) {
    match *shape {
        ToolShape::Line { from, to, .. } => segment(Vec3::from_array(from), Vec3::from_array(to)),
        ToolShape::WireBox {
            center, rotation, size, ..
        } => wire_box(
            Vec3::from_array(center),
            rotation_or_identity(rotation),
            Vec3::from_array(size),
            segment,
        ),
        ToolShape::WireSphere {
            center,
            rotation,
            radius,
            ..
        } => wire_sphere_oriented(
            Vec3::from_array(center),
            rotation_or_identity(rotation),
            radius,
            segment,
        ),
        ToolShape::WireDisc {
            center, normal, radius, ..
        } => wire_disc(Vec3::from_array(center), Vec3::from_array(normal), radius, segment),
        _ => {}
    }
}

/// A `size.x` by `size.y` rectangle around `center` in the local XY plane of
/// `rotation`, facing its +Z. Corners run counter-clockwise from (-x, -y).
pub fn wire_rect(center: Vec3, rotation: Quat, size: Vec2, segment: &mut impl FnMut(Vec3, Vec3)) {
    let half = size * 0.5;
    let corners = [
        Vec3::new(-half.x, -half.y, 0.0),
        Vec3::new(half.x, -half.y, 0.0),
        Vec3::new(half.x, half.y, 0.0),
        Vec3::new(-half.x, half.y, 0.0),
    ]
    .map(|corner| center + rotation * corner);
    for index in 0..corners.len() {
        segment(corners[index], corners[(index + 1) % corners.len()]);
    }
}

/// The twelve edges of a `size` box around `center`, turned by `rotation`.
pub fn wire_box(center: Vec3, rotation: Quat, size: Vec3, segment: &mut impl FnMut(Vec3, Vec3)) {
    let half = size * 0.5;
    let corner = |index: usize| {
        center
            + rotation
                * (half
                    * Vec3::new(
                        if index & 1 == 0 { -1.0 } else { 1.0 },
                        if index & 2 == 0 { -1.0 } else { 1.0 },
                        if index & 4 == 0 { -1.0 } else { 1.0 },
                    ))
    };
    // Each corner joins the corners that differ from it in one axis.
    for from in 0..8 {
        for axis in [1, 2, 4] {
            if from & axis == 0 {
                segment(corner(from), corner(from | axis));
            }
        }
    }
}

fn circle(center: Vec3, u: Vec3, v: Vec3, radius: f32, segment: &mut impl FnMut(Vec3, Vec3)) {
    let point = |step: usize| {
        let angle = step as f32 / CIRCLE_SEGMENTS as f32 * std::f32::consts::TAU;
        center + (u * angle.cos() + v * angle.sin()) * radius
    };
    for step in 0..CIRCLE_SEGMENTS {
        segment(point(step), point(step + 1));
    }
}

#[cfg(test)]
#[path = "../tests/world_view_geometry.rs"]
mod tests;
