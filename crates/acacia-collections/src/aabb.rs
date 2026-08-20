use glam::Vec3;
use serde::{Deserialize, Serialize};

/// An axis-aligned bounding box defined by its min and max corners.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aabb3D {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb3D {
    /// Construct from min and max corners.
    ///
    /// Caller must ensure `min <= max` componentwise. Violations are caught in
    /// debug builds via `debug_assert!`; in release, the AABB is constructed
    /// as-given and downstream queries may return surprising results.
    pub fn from_min_max(min: Vec3, max: Vec3) -> Self {
        debug_assert!(
            min.cmple(max).all(),
            "Aabb3D::from_min_max: min must be <= max componentwise"
        );
        Self { min, max }
    }

    pub fn from_center_half_extents(center: Vec3, half_extents: Vec3) -> Self {
        Self {
            min: center - half_extents,
            max: center + half_extents,
        }
    }

    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    pub fn half_extents(&self) -> Vec3 {
        (self.max - self.min) * 0.5
    }

    pub fn extents(&self) -> Vec3 {
        self.max - self.min
    }

    pub fn surface_area(&self) -> f32 {
        let e = self.extents();
        2.0 * (e.x * e.y + e.y * e.z + e.z * e.x)
    }

    pub fn volume(&self) -> f32 {
        let e = self.extents();
        e.x * e.y * e.z
    }

    pub fn union(&self, other: &Aabb3D) -> Aabb3D {
        Aabb3D {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    pub fn merged_with_point(&self, p: Vec3) -> Aabb3D {
        Aabb3D {
            min: self.min.min(p),
            max: self.max.max(p),
        }
    }

    pub fn contains_point(&self, p: Vec3) -> bool {
        p.cmpge(self.min).all() && p.cmple(self.max).all()
    }

    pub fn intersects(&self, other: &Aabb3D) -> bool {
        self.min.cmple(other.max).all() && self.max.cmpge(other.min).all()
    }

    pub fn intersects_sphere(&self, center: Vec3, radius: f32) -> bool {
        let closest = self.closest_point(center);
        let delta = closest - center;
        delta.length_squared() <= radius * radius
    }

    pub fn closest_point(&self, p: Vec3) -> Vec3 {
        p.clamp(self.min, self.max)
    }

    pub fn corners(&self) -> [Vec3; 8] {
        let mn = self.min;
        let mx = self.max;
        [
            Vec3::new(mn.x, mn.y, mn.z),
            Vec3::new(mx.x, mn.y, mn.z),
            Vec3::new(mn.x, mx.y, mn.z),
            Vec3::new(mx.x, mx.y, mn.z),
            Vec3::new(mn.x, mn.y, mx.z),
            Vec3::new(mx.x, mn.y, mx.z),
            Vec3::new(mn.x, mx.y, mx.z),
            Vec3::new(mx.x, mx.y, mx.z),
        ]
    }
}

/// A plane defined by an outward-pointing normal and an offset `d` such that
/// the plane satisfies `normal . p = d`.
///
/// In a `Frustum`, plane normals point *inward* — into the volume the frustum
/// bounds. `signed_distance` is positive when the point lies on the side the
/// normal points toward, so a positive value for every frustum plane means the
/// point is inside the frustum.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Plane {
    pub normal: Vec3,
    pub d: f32,
}

impl Plane {
    pub fn new(normal: Vec3, d: f32) -> Self {
        Self { normal, d }
    }

    pub fn from_normal_and_point(normal: Vec3, point: Vec3) -> Self {
        Self {
            normal,
            d: normal.dot(point),
        }
    }

    /// Signed distance from `p` to the plane.
    ///
    /// Positive means `p` lies in the half-space the normal points toward;
    /// negative means the opposite half-space; zero means on the plane.
    pub fn signed_distance(&self, p: Vec3) -> f32 {
        self.normal.dot(p) - self.d
    }
}

/// A view frustum defined by six half-spaces with inward-facing plane normals.
///
/// A point is inside the frustum iff `signed_distance` is non-negative for
/// every plane.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Frustum {
    pub planes: [Plane; 6],
}

impl Frustum {
    pub fn new(planes: [Plane; 6]) -> Self {
        Self { planes }
    }

    /// Conservative frustum-AABB overlap test using the p-vertex method.
    ///
    /// For each inward-facing plane, picks the AABB corner farthest along the
    /// plane normal; if even that corner is in the outside half-space, the
    /// AABB cannot intersect the frustum. May return `true` for some boxes
    /// that lie entirely outside the frustum but straddle multiple plane
    /// extensions — acceptable conservatism for culling.
    pub fn intersects_aabb(&self, aabb: &Aabb3D) -> bool {
        for plane in &self.planes {
            let p_vertex = Vec3::new(
                if plane.normal.x >= 0.0 {
                    aabb.max.x
                } else {
                    aabb.min.x
                },
                if plane.normal.y >= 0.0 {
                    aabb.max.y
                } else {
                    aabb.min.y
                },
                if plane.normal.z >= 0.0 {
                    aabb.max.z
                } else {
                    aabb.min.z
                },
            );
            if plane.signed_distance(p_vertex) < 0.0 {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
#[path = "tests/aabb/mod.rs"]
mod tests;
