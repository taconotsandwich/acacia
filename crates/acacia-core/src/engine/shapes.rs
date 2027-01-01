//! Shapes and colors made from engine numbers, which nobody checked the way
//! the script constructors check theirs.

use glam::{Vec2, Vec3};

use super::ToScript;
use crate::{Aabb3D, Color, Frustum, Plane, Ray, Rect};

/// The box from `min` to `max`, whatever they hold.
#[inline]
pub fn aabb3d(min: Vec3, max: Vec3) -> Aabb3D {
    Aabb3D::unchecked(min.to_script(), max.to_script())
}

/// The rectangle at `x` and `y` of `width` and `height`, whatever they hold.
#[inline]
pub const fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::unchecked(x, y, width, height)
}

/// The rectangle from `min` to `max`, whatever they hold.
#[inline]
pub fn rect_between(min: Vec2, max: Vec2) -> Rect {
    rect(min.x, min.y, max.x - min.x, max.y - min.y)
}

/// The ray from `origin` along `direction`, which has length 1 already.
#[inline]
pub fn ray(origin: Vec3, direction: Vec3) -> Ray {
    Ray::unchecked(origin.to_script(), direction.to_script())
}

/// The color nearest to the sRGB-encoded channels: each is clamped to
/// `0..=1`, and a NaN is 0.
#[inline]
pub const fn color(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color::clamped(r, g, b, a)
}

/// `color` when every channel lies in `0..=1`. The C ABI hands over colors in
/// C# memory, which no constructor checked.
#[inline]
pub const fn checked_color(color: &Color) -> Option<Color> {
    Color::try_new(color.r(), color.g(), color.b(), color.a())
}

/// The frustum of `planes`: left, right, bottom, top, near and far.
#[inline]
pub const fn frustum([left, right, bottom, top, near, far]: [Plane; 6]) -> Frustum {
    Frustum::new(left, right, bottom, top, near, far)
}

/// The planes of `frustum`: left, right, bottom, top, near and far.
#[inline]
pub const fn frustum_planes(frustum: &Frustum) -> &[Plane; 6] {
    frustum.planes()
}

#[cfg(test)]
#[path = "../tests/refusals.rs"]
mod tests;
