use super::SkinnedMeshRenderer3D;
use acacia_core::Aabb3D;
use glam::{Mat4, Vec3};

pub(super) fn morph_bounds(deltas: &[[f32; 3]]) -> Option<Aabb3D> {
    let mut min = Vec3::ZERO;
    let mut max = Vec3::ZERO;
    for &delta in deltas {
        let delta = Vec3::from_array(delta);
        if !delta.is_finite() {
            return None;
        }
        min = min.min(delta);
        max = max.max(delta);
    }
    Some(Aabb3D::new(min, max))
}

impl SkinnedMeshRenderer3D {
    /// Conservative local bounds for the current GPU deformation inputs.
    /// Positive normalized skin weights form a convex combination of transformed
    /// points. The union over used joints therefore bounds every skinned vertex.
    /// Morph extrema are refreshed only when the accumulated deltas change.
    /// None means the inputs cannot provide finite bounds; callers must not cull.
    pub fn local_bounds(&self, base: &Aabb3D) -> Option<Aabb3D> {
        let mut min = base.min;
        let mut max = base.max;
        if !self.morph_position_deltas.is_empty() {
            let morph = self.morph_position_bounds.as_ref()?;
            min += morph.min;
            max += morph.max;
        }
        if !min.is_finite() || !max.is_finite() || min.cmpgt(max).any() {
            return None;
        }
        let center = min * 0.5 + max * 0.5;
        let extents = max * 0.5 - min * 0.5;
        for &joint in &self.used_joints {
            let Some(matrix) = self.skin_matrices.get(joint as usize) else {
                continue;
            };
            let (joint_min, joint_max) = transform_bounds(*matrix, center, extents)?;
            min = min.min(joint_min);
            max = max.max(joint_max);
        }
        Some(Aabb3D::new(min, max))
    }
}

fn transform_bounds(matrix: Mat4, center: Vec3, extents: Vec3) -> Option<(Vec3, Vec3)> {
    let center = matrix.transform_point3(center);
    let extents = matrix.x_axis.truncate().abs() * extents.x
        + matrix.y_axis.truncate().abs() * extents.y
        + matrix.z_axis.truncate().abs() * extents.z;
    let min = center - extents;
    let max = center + extents;
    (min.is_finite() && max.is_finite()).then_some((min, max))
}
