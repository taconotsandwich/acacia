//! World-space wireframes shared by gizmo drawers and the built-in authoring
//! guides. Each shape hands its segments to `segment` in a fixed order.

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
    for (u, v) in [(Vec3::X, Vec3::Y), (Vec3::X, Vec3::Z), (Vec3::Y, Vec3::Z)] {
        circle(center, u, v, radius, segment);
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
