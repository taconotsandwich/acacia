use glam::{Mat4, Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::Aabb3D;

/// A plane defined by a normal and scalar offset `d` such that the plane
/// equation is `normal.dot(p) + d = 0`, the convention of .NET
/// `System.Numerics.Plane`, its C# twin.
///
/// `signed_distance(p)` computes `normal.dot(p) + d`, which is positive on the
/// half-space `normal` points into.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plane {
    pub normal: Vec3,
    pub d: f32,
}

impl Plane {
    /// Construct from `normal` and plane offset `d` (`normal.dot(p) + d = 0`).
    pub const fn new(normal: Vec3, d: f32) -> Self {
        Self { normal, d }
    }

    /// Construct from `normal` and a `point` lying on the plane.
    pub fn from_normal_and_point(normal: Vec3, point: Vec3) -> Self {
        Self {
            normal,
            d: -normal.dot(point),
        }
    }

    /// Return this plane with a unit-length normal (when non-zero), scaling `d` to match.
    pub fn normalized(self) -> Self {
        let len = self.normal.length();
        if len > 0.0 {
            Self {
                normal: self.normal / len,
                d: self.d / len,
            }
        } else {
            self
        }
    }

    /// Signed distance from `p` to the plane (`normal.dot(p) + d`).
    pub fn signed_distance(&self, p: Vec3) -> f32 {
        self.normal.dot(p) + self.d
    }
}

/// A view frustum defined by six half-spaces with inward-facing plane normals.
///
/// A point is inside the frustum iff `signed_distance` is non-negative for
/// every plane.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frustum {
    pub planes: [Plane; 6],
}

impl Frustum {
    /// Construct from six inward-facing half-space planes.
    pub const fn new(planes: [Plane; 6]) -> Self {
        Self { planes }
    }

    /// Extract normalized inward-facing frustum planes from a view-projection matrix.
    ///
    /// Assumes the engine's `[0, 1]` clip-space depth convention (`-w <= x <= w`,
    /// `-w <= y <= w`, `0 <= z <= w`). Clip-space rows yield `n.dot(p) + w >= 0`,
    /// which maps to [`Plane`] with `normal = n / |n|` and `d = w / |n|` so
    /// `normal.dot(p) + d >= 0`.
    pub fn from_view_proj(vp: Mat4) -> Self {
        let row0 = vp.row(0);
        let row1 = vp.row(1);
        let row2 = vp.row(2);
        let row3 = vp.row(3);
        let raw = [row3 + row0, row3 - row0, row3 + row1, row3 - row1, row2, row3 - row2];
        Self {
            planes: raw.map(plane_from_clip_row),
        }
    }

    /// Returns `true` when the sphere `(center, radius)` intersects or lies inside all six planes.
    pub fn contains_sphere(&self, center: Vec3, radius: f32) -> bool {
        self.planes.iter().all(|plane| plane.signed_distance(center) >= -radius)
    }

    /// Conservative frustum-AABB overlap test using the p-vertex method.
    pub fn intersects_aabb(&self, aabb: &Aabb3D) -> bool {
        for plane in &self.planes {
            let p_vertex = Vec3::new(
                if plane.normal.x >= 0.0 { aabb.max.x } else { aabb.min.x },
                if plane.normal.y >= 0.0 { aabb.max.y } else { aabb.min.y },
                if plane.normal.z >= 0.0 { aabb.max.z } else { aabb.min.z },
            );
            if plane.signed_distance(p_vertex) < 0.0 {
                return false;
            }
        }
        true
    }
}

fn plane_from_clip_row(row: Vec4) -> Plane {
    let normal = Vec3::new(row.x, row.y, row.z);
    let len = normal.length();
    if len > 0.0 {
        Plane {
            normal: normal / len,
            d: row.w / len,
        }
    } else {
        Plane { normal, d: row.w }
    }
}

#[cfg(test)]
#[path = "tests/frustum/mod.rs"]
mod tests;
