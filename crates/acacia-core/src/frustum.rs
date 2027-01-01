use serde::{Deserialize, Serialize};

use crate::{Aabb3D, Matrix4x4, Vector3, Vector4};

/// A plane defined by a normal and scalar offset `d` such that the plane
/// equation is `normal.dot(p) + d = 0`, the convention of .NET
/// `System.Numerics.Plane`, its C# twin.
///
/// `signed_distance(p)` computes `normal.dot(p) + d`, which is positive on the
/// half-space `normal` points into.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plane {
    pub normal: Vector3,
    pub d: f32,
}

impl Plane {
    /// Construct from `normal` and plane offset `d` (`normal.dot(p) + d = 0`).
    pub const fn new(normal: Vector3, d: f32) -> Self {
        Self { normal, d }
    }

    /// Construct from `normal` and a `point` lying on the plane.
    pub fn from_normal_and_point(normal: Vector3, point: Vector3) -> Self {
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
    pub fn signed_distance(&self, p: Vector3) -> f32 {
        self.normal.dot(p) + self.d
    }
}

/// A view frustum: the space in front of six planes whose normals point inward.
///
/// A point is inside the frustum iff `signed_distance` is non-negative for
/// every plane.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frustum {
    planes: [Plane; 6],
}

impl Frustum {
    /// The frustum between six planes whose normals point inward.
    pub const fn new(left: Plane, right: Plane, bottom: Plane, top: Plane, near: Plane, far: Plane) -> Self {
        Self {
            planes: [left, right, bottom, top, near, far],
        }
    }

    /// The left plane.
    pub const fn left(&self) -> Plane {
        self.planes[0]
    }

    /// The right plane.
    pub const fn right(&self) -> Plane {
        self.planes[1]
    }

    /// The bottom plane.
    pub const fn bottom(&self) -> Plane {
        self.planes[2]
    }

    /// The top plane.
    pub const fn top(&self) -> Plane {
        self.planes[3]
    }

    /// The near plane.
    pub const fn near(&self) -> Plane {
        self.planes[4]
    }

    /// The far plane.
    pub const fn far(&self) -> Plane {
        self.planes[5]
    }

    pub(crate) const fn planes(&self) -> &[Plane; 6] {
        &self.planes
    }

    /// Extract normalized inward-facing frustum planes from a view-projection matrix.
    ///
    /// Assumes the engine's `[0, 1]` clip-space depth convention (`-w <= x <= w`,
    /// `-w <= y <= w`, `0 <= z <= w`). The matrix columns yield `n.dot(p) + w >= 0`,
    /// which maps to [`Plane`] with `normal = n / |n|` and `d = w / |n|` so
    /// `normal.dot(p) + d >= 0`.
    pub fn from_view_proj(vp: Matrix4x4) -> Self {
        let [x, y, z, w] = vp.transpose().rows();
        Self {
            planes: [w + x, w - x, w + y, w - y, z, w - z].map(plane_from_clip_column),
        }
    }

    /// Returns `true` when the sphere `(center, radius)` intersects or lies inside all six planes.
    pub fn contains_sphere(&self, center: Vector3, radius: f32) -> bool {
        self.planes.iter().all(|plane| plane.signed_distance(center) >= -radius)
    }

    /// Conservative frustum-AABB overlap test using the p-vertex method.
    pub fn intersects_aabb(&self, aabb: &Aabb3D) -> bool {
        let (min, max) = (aabb.min(), aabb.max());
        for plane in &self.planes {
            let p_vertex = Vector3::new(
                if plane.normal.x >= 0.0 { max.x } else { min.x },
                if plane.normal.y >= 0.0 { max.y } else { min.y },
                if plane.normal.z >= 0.0 { max.z } else { min.z },
            );
            if plane.signed_distance(p_vertex) < 0.0 {
                return false;
            }
        }
        true
    }
}

fn plane_from_clip_column(column: Vector4) -> Plane {
    let normal = column.as_vector3();
    let len = normal.length();
    if len > 0.0 {
        Plane {
            normal: normal / len,
            d: column.w / len,
        }
    } else {
        Plane { normal, d: column.w }
    }
}

#[cfg(test)]
#[path = "tests/frustum/mod.rs"]
mod tests;
