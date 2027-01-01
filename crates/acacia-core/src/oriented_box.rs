use serde::{Deserialize, Serialize};

use crate::{Quaternion, Vector3};

/// A solid box turned by `rotation`: the points within `half_extents` of
/// `center` along each of its rotated axes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "OrientedBoxRepr")]
pub struct OrientedBox {
    center: Vector3,
    half_extents: Vector3,
    rotation: Quaternion,
}

#[derive(Deserialize)]
#[serde(rename = "OrientedBox", deny_unknown_fields)]
struct OrientedBoxRepr {
    center: Vector3,
    half_extents: Vector3,
    rotation: Quaternion,
}

impl TryFrom<OrientedBoxRepr> for OrientedBox {
    type Error = &'static str;

    fn try_from(repr: OrientedBoxRepr) -> Result<Self, Self::Error> {
        Self::try_new(repr.center, repr.half_extents, repr.rotation).ok_or(REFUSED)
    }
}

const REFUSED: &str = "OrientedBox center and rotation must be finite, and its half extents finite and not negative";

impl OrientedBox {
    /// A box of `half_extents` around `center`, turned by `rotation`.
    ///
    /// # Panics
    ///
    /// When a number is not finite or a half extent is negative.
    pub const fn new(center: Vector3, half_extents: Vector3, rotation: Quaternion) -> Self {
        match Self::try_new(center, half_extents, rotation) {
            Some(oriented_box) => oriented_box,
            None => panic!("{}", REFUSED),
        }
    }

    const fn try_new(center: Vector3, half_extents: Vector3, rotation: Quaternion) -> Option<Self> {
        let Vector3 { x, y, z } = half_extents;
        let sized = half_extents.is_finite() && x >= 0.0 && y >= 0.0 && z >= 0.0;
        if sized && center.is_finite() && rotation.is_finite() {
            Some(Self {
                center,
                half_extents,
                rotation,
            })
        } else {
            None
        }
    }

    /// The center of the box.
    pub const fn center(&self) -> Vector3 {
        self.center
    }

    /// Half the size of the box along each of its own axes, never negative.
    pub const fn half_extents(&self) -> Vector3 {
        self.half_extents
    }

    /// How the box is turned around its center.
    pub const fn rotation(&self) -> Quaternion {
        self.rotation
    }

    /// Whether `point` lies inside the box or on its faces.
    pub fn contains_point(&self, point: Vector3) -> bool {
        let offset = self.to_local(point).abs();
        let half = self.half_extents;
        offset.x <= half.x && offset.y <= half.y && offset.z <= half.z
    }

    /// The point of the solid box closest to `point`: `point` itself when inside.
    pub fn closest_point(&self, point: Vector3) -> Vector3 {
        let local = self.to_local(point).clamp(-self.half_extents, self.half_extents);
        self.center + local.transform_by_quaternion(self.rotation)
    }

    /// The eight corners of the box: bit 0 of the index picks the positive x
    /// face, bit 1 the positive y face and bit 2 the positive z face.
    pub fn corners(&self) -> [Vector3; 8] {
        let half = self.half_extents;
        core::array::from_fn(|index| {
            let sign = |bit: usize| if index & bit == 0 { -1.0 } else { 1.0 };
            let corner = Vector3::new(half.x * sign(1), half.y * sign(2), half.z * sign(4));
            self.center + corner.transform_by_quaternion(self.rotation)
        })
    }

    /// `point` in the box's own frame: centered on it and turned back by its rotation.
    pub(crate) fn to_local(self, point: Vector3) -> Vector3 {
        (point - self.center).transform_by_quaternion(self.rotation.inverse())
    }
}

#[cfg(test)]
#[path = "tests/oriented_box.rs"]
mod tests;
