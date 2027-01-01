use serde::{Deserialize, Serialize};

use crate::{Aabb3D, OrientedBox, Plane, Sphere, Triangle, Vector3};

/// A ray: a half-line from an origin along a direction of length 1, so a
/// distance along it is in the units of the scene.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RayRepr")]
pub struct Ray {
    origin: Vector3,
    direction: Vector3,
}

#[derive(Deserialize)]
#[serde(rename = "Ray", deny_unknown_fields)]
struct RayRepr {
    origin: Vector3,
    direction: Vector3,
}

impl TryFrom<RayRepr> for Ray {
    type Error = &'static str;

    fn try_from(repr: RayRepr) -> Result<Self, Self::Error> {
        Self::try_new(repr.origin, repr.direction).ok_or(REFUSED)
    }
}

const REFUSED: &str = "Ray origin and direction must be finite, and its direction not zero";

impl Ray {
    /// The ray from `origin` along `direction`, which is normalized.
    ///
    /// # Panics
    ///
    /// When `origin` or `direction` is not finite, or `direction` is zero;
    /// [`Self::try_new`] reports the same cases as `None`.
    pub fn new(origin: Vector3, direction: Vector3) -> Self {
        Self::try_new(origin, direction).unwrap_or_else(|| panic!("{REFUSED}"))
    }

    /// The ray from `origin` along `direction`, which is normalized, or `None`
    /// when `origin` or `direction` is not finite, or `direction` is zero.
    pub fn try_new(origin: Vector3, direction: Vector3) -> Option<Self> {
        // Scaled by its largest component first, a direction of any size has a
        // length that neither overflows nor vanishes.
        let largest = direction.abs().to_array().into_iter().fold(0.0, f32::max);
        if !origin.is_finite() || !direction.is_finite() || largest == 0.0 {
            return None;
        }
        Some(Self {
            origin,
            direction: (direction / largest).normalize(),
        })
    }

    /// The ray from `origin` along `direction`, which has length 1.
    pub(crate) const fn unchecked(origin: Vector3, direction: Vector3) -> Self {
        Self { origin, direction }
    }

    /// Where the ray starts.
    pub const fn origin(&self) -> Vector3 {
        self.origin
    }

    /// Where the ray points, with length 1.
    pub const fn direction(&self) -> Vector3 {
        self.direction
    }

    /// Returns the point at `distance` along the ray.
    pub fn get_point(&self, distance: f32) -> Vector3 {
        self.origin + self.direction * distance
    }

    /// The point of the ray closest to `point`.
    pub fn closest_point(&self, point: Vector3) -> Vector3 {
        self.get_point((point - self.origin).dot(self.direction).max(0.0))
    }

    /// The distance along the ray at which it
    /// enters `aabb`; 0 when the origin is inside. `None` when it misses.
    pub fn intersect_aabb(&self, aabb: &Aabb3D) -> Option<f32> {
        slab_entry(
            self.origin.to_array(),
            self.direction.to_array(),
            aabb.min().to_array(),
            aabb.max().to_array(),
        )
    }

    /// The distance along the ray at which it
    /// enters `oriented_box`; 0 when the origin is inside. `None` when it misses.
    pub fn intersect_oriented_box(&self, oriented_box: &OrientedBox) -> Option<f32> {
        let direction = self
            .direction
            .transform_by_quaternion(oriented_box.rotation().inverse());
        slab_entry(
            oriented_box.to_local(self.origin).to_array(),
            direction.to_array(),
            (-oriented_box.half_extents()).to_array(),
            oriented_box.half_extents().to_array(),
        )
    }

    /// The distance along the ray at which it
    /// crosses `plane`, from either side. `None` when it runs parallel to the
    /// plane or the plane lies behind its origin.
    pub fn intersect_plane(&self, plane: &Plane) -> Option<f32> {
        let approach = plane.normal.dot(self.direction);
        if approach == 0.0 {
            return None;
        }
        let distance = -plane.signed_distance(self.origin) / approach;
        (distance >= 0.0 && distance.is_finite()).then_some(distance)
    }

    /// The distance along the ray at which it
    /// enters `sphere`; 0 when the origin is inside. `None` when it misses.
    pub fn intersect_sphere(&self, sphere: &Sphere) -> Option<f32> {
        let offset = self.origin - sphere.center();
        round_entry(
            offset.dot(self.direction),
            offset.length_squared() - sphere.radius() * sphere.radius(),
        )
    }

    /// The distance along the ray at which it
    /// hits `triangle` from either side. `None` when it misses or runs
    /// parallel to the triangle's plane.
    pub fn intersect_triangle(&self, triangle: &Triangle) -> Option<f32> {
        // Moller-Trumbore: solve origin + t * direction = a + u * ab + v * ac.
        let ab = triangle.b - triangle.a;
        let ac = triangle.c - triangle.a;
        let across = self.direction.cross(ac);
        let determinant = ab.dot(across);
        let parallel = f32::EPSILON * ab.cross(ac).length();
        if determinant.abs() <= parallel {
            return None;
        }
        let inverse = 1.0 / determinant;
        let from_a = self.origin - triangle.a;
        let u = from_a.dot(across) * inverse;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let up = from_a.cross(ab);
        let v = self.direction.dot(up) * inverse;
        if v < 0.0 || u + v > 1.0 {
            return None;
        }
        let distance = ac.dot(up) * inverse;
        (distance >= 0.0).then_some(distance)
    }
}

/// The slab-method entry of the ray `origin + t * direction` into the box
/// from `min` to `max`: the smallest `t >= 0` inside it.
pub(crate) fn slab_entry<const N: usize>(
    origin: [f32; N],
    direction: [f32; N],
    min: [f32; N],
    max: [f32; N],
) -> Option<f32> {
    let mut entry = 0.0_f32;
    let mut exit = f32::INFINITY;
    for axis in 0..N {
        let (start, step) = (origin[axis], direction[axis]);
        if step == 0.0 {
            if start < min[axis] || start > max[axis] {
                return None;
            }
            continue;
        }
        let near = (min[axis] - start) / step;
        let far = (max[axis] - start) / step;
        entry = entry.max(near.min(far));
        exit = exit.min(near.max(far));
        if entry > exit {
            return None;
        }
    }
    Some(entry)
}

/// The entry of a ray into a sphere or circle, from the dot of the origin's
/// offset from the center with the direction (`along`) and the offset's squared
/// length less the squared radius (`outside`): 0 when the origin is inside.
pub(crate) fn round_entry(along: f32, outside: f32) -> Option<f32> {
    if outside <= 0.0 {
        return Some(0.0);
    }
    let discriminant = along * along - outside;
    if along >= 0.0 || discriminant < 0.0 {
        return None;
    }
    Some(-along - libm::sqrtf(discriminant))
}

#[cfg(test)]
#[path = "tests/ray/mod.rs"]
mod tests;
