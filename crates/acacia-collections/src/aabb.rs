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
mod tests {
    use super::*;

    fn unit_box() -> Aabb3D {
        Aabb3D::from_min_max(Vec3::ZERO, Vec3::ONE)
    }

    #[test]
    fn from_center_half_extents_roundtrip() {
        let a = Aabb3D::from_center_half_extents(Vec3::new(1.0, 2.0, 3.0), Vec3::splat(0.5));
        assert_eq!(a.center(), Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(a.half_extents(), Vec3::splat(0.5));
        assert_eq!(a.extents(), Vec3::splat(1.0));
    }

    #[test]
    fn surface_area_and_volume() {
        let a = Aabb3D::from_min_max(Vec3::ZERO, Vec3::new(2.0, 3.0, 4.0));
        assert_eq!(a.volume(), 24.0);
        assert_eq!(a.surface_area(), 2.0 * (6.0 + 12.0 + 8.0));
    }

    #[test]
    fn intersects_touching_face_returns_true() {
        let a = Aabb3D::from_min_max(Vec3::ZERO, Vec3::ONE);
        let b = Aabb3D::from_min_max(Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 1.0, 1.0));
        assert!(a.intersects(&b));
    }

    #[test]
    fn intersects_separated_returns_false() {
        let a = Aabb3D::from_min_max(Vec3::ZERO, Vec3::ONE);
        let b = Aabb3D::from_min_max(Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 1.0, 1.0));
        assert!(!a.intersects(&b));
    }

    #[test]
    fn intersects_nested_returns_true() {
        let outer = Aabb3D::from_min_max(Vec3::splat(-2.0), Vec3::splat(2.0));
        let inner = unit_box();
        assert!(outer.intersects(&inner));
        assert!(inner.intersects(&outer));
    }

    #[test]
    fn intersects_identical_returns_true() {
        let a = unit_box();
        assert!(a.intersects(&a));
    }

    #[test]
    fn zero_volume_aabb_behaves() {
        let p = Vec3::new(0.5, 0.5, 0.5);
        let degenerate = Aabb3D::from_min_max(p, p);
        assert!(degenerate.contains_point(p));
        let outer = Aabb3D::from_min_max(Vec3::ZERO, Vec3::ONE);
        assert!(outer.intersects(&degenerate));
        assert!(degenerate.intersects(&outer));
    }

    #[test]
    fn intersects_sphere_tangent_on_face() {
        let a = unit_box();
        let center = Vec3::new(1.5, 0.5, 0.5);
        assert!(a.intersects_sphere(center, 0.5));
        assert!(!a.intersects_sphere(center, 0.49));
    }

    #[test]
    fn intersects_sphere_far_away() {
        let a = unit_box();
        assert!(!a.intersects_sphere(Vec3::splat(100.0), 1.0));
    }

    #[test]
    fn plane_new_signed_distance() {
        let p = Plane::new(Vec3::X, 2.0);
        assert_eq!(p.signed_distance(Vec3::new(5.0, 0.0, 0.0)), 3.0);
        assert_eq!(p.signed_distance(Vec3::new(2.0, 9.0, -4.0)), 0.0);
    }

    #[test]
    fn intersects_sphere_fully_inside() {
        let a = unit_box();
        assert!(a.intersects_sphere(Vec3::splat(0.5), 0.1));
    }

    #[test]
    fn union_of_disjoint_aabbs() {
        let a = Aabb3D::from_min_max(Vec3::ZERO, Vec3::ONE);
        let b = Aabb3D::from_min_max(Vec3::splat(2.0), Vec3::splat(3.0));
        let u = a.union(&b);
        assert_eq!(u.min, Vec3::ZERO);
        assert_eq!(u.max, Vec3::splat(3.0));
    }

    #[test]
    fn merged_with_point_expands_bounds() {
        let a = unit_box();
        let merged = a.merged_with_point(Vec3::new(-1.0, 2.0, 0.5));
        assert_eq!(merged.min, Vec3::new(-1.0, 0.0, 0.0));
        assert_eq!(merged.max, Vec3::new(1.0, 2.0, 1.0));
    }

    #[test]
    fn corners_returns_eight_unique() {
        let a = unit_box();
        let cs = a.corners();
        for i in 0..8 {
            for j in (i + 1)..8 {
                assert_ne!(cs[i], cs[j], "corner {} == corner {}", i, j);
            }
        }
    }

    #[test]
    fn closest_point_inside_returns_self() {
        let a = unit_box();
        let p = Vec3::new(0.3, 0.7, 0.2);
        assert_eq!(a.closest_point(p), p);
    }

    #[test]
    fn closest_point_outside_projects_to_boundary() {
        let a = unit_box();
        let p = Vec3::new(2.0, -1.0, 0.5);
        assert_eq!(a.closest_point(p), Vec3::new(1.0, 0.0, 0.5));
    }

    fn unit_frustum() -> Frustum {
        Frustum::new([
            Plane::from_normal_and_point(Vec3::X, Vec3::new(-1.0, 0.0, 0.0)),
            Plane::from_normal_and_point(Vec3::NEG_X, Vec3::new(1.0, 0.0, 0.0)),
            Plane::from_normal_and_point(Vec3::Y, Vec3::new(0.0, -1.0, 0.0)),
            Plane::from_normal_and_point(Vec3::NEG_Y, Vec3::new(0.0, 1.0, 0.0)),
            Plane::from_normal_and_point(Vec3::Z, Vec3::new(0.0, 0.0, -1.0)),
            Plane::from_normal_and_point(Vec3::NEG_Z, Vec3::new(0.0, 0.0, 1.0)),
        ])
    }

    #[test]
    fn frustum_aabb_fully_inside() {
        let f = unit_frustum();
        let a = Aabb3D::from_min_max(Vec3::splat(-0.5), Vec3::splat(0.5));
        assert!(f.intersects_aabb(&a));
    }

    #[test]
    fn frustum_aabb_fully_outside() {
        let f = unit_frustum();
        let a = Aabb3D::from_min_max(Vec3::splat(9.0), Vec3::splat(11.0));
        assert!(!f.intersects_aabb(&a));
    }

    #[test]
    fn frustum_aabb_straddling_face() {
        let f = unit_frustum();
        let a = Aabb3D::from_min_max(Vec3::new(0.5, -0.5, -0.5), Vec3::new(1.5, 0.5, 0.5));
        assert!(f.intersects_aabb(&a));
    }

    #[test]
    fn frustum_aabb_touching_face_from_inside() {
        let f = unit_frustum();
        let a = Aabb3D::from_min_max(Vec3::new(-1.0, -0.5, -0.5), Vec3::new(0.0, 0.5, 0.5));
        assert!(f.intersects_aabb(&a));
    }

    #[test]
    fn plane_signed_distance_sign_convention() {
        let plane = Plane::from_normal_and_point(Vec3::X, Vec3::ZERO);
        assert!(plane.signed_distance(Vec3::new(1.0, 0.0, 0.0)) > 0.0);
        assert!(plane.signed_distance(Vec3::new(-1.0, 0.0, 0.0)) < 0.0);
        assert_eq!(plane.signed_distance(Vec3::ZERO), 0.0);
    }
}
