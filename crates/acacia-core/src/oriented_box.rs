use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

/// A solid box turned by `rotation`: the points within `half_extents` of
/// `center` along each of its rotated axes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrientedBox {
    pub center: Vec3,
    pub half_extents: Vec3,
    pub rotation: Quat,
}

impl OrientedBox {
    /// A box of `half_extents` around `center`, turned by `rotation`.
    pub const fn new(center: Vec3, half_extents: Vec3, rotation: Quat) -> Self {
        Self {
            center,
            half_extents,
            rotation,
        }
    }

    /// Whether `point` lies inside the box or on its faces.
    pub fn contains_point(&self, point: Vec3) -> bool {
        self.to_local(point).abs().cmple(self.half_extents).all()
    }

    /// The point of the solid box closest to `point`: `point` itself when inside.
    pub fn closest_point(&self, point: Vec3) -> Vec3 {
        let local = self.to_local(point).clamp(-self.half_extents, self.half_extents);
        self.center + self.rotation * local
    }

    /// The eight corners of the box: bit 0 of the index picks the positive x
    /// face, bit 1 the positive y face and bit 2 the positive z face.
    pub fn corners(&self) -> [Vec3; 8] {
        let half = self.half_extents;
        core::array::from_fn(|index| {
            let sign = |bit: usize| if index & bit == 0 { -1.0 } else { 1.0 };
            self.center + self.rotation * Vec3::new(half.x * sign(1), half.y * sign(2), half.z * sign(4))
        })
    }

    /// `point` in the box's own frame: centered on it and turned back by its rotation.
    pub(crate) fn to_local(self, point: Vec3) -> Vec3 {
        self.rotation.inverse() * (point - self.center)
    }
}

#[cfg(test)]
#[path = "tests/oriented_box.rs"]
mod tests;
