use super::SkinnedMeshRenderer;
use acacia_core::Aabb3D;
use acacia_core::engine::{ToGlam, ToScript};
use glam::{Mat4, Vec3};

impl SkinnedMeshRenderer {
    /// Conservative local bounds for the current GPU deformation inputs.
    /// Positive normalized skin weights form a convex combination of transformed
    /// points. The union over used joints therefore bounds every skinned vertex.
    /// The morph box comes from per-target extents and is refreshed only when
    /// the active weights change.
    /// None means the inputs cannot provide finite bounds; callers must not cull.
    pub fn local_bounds(&self, base: &Aabb3D) -> Option<Aabb3D> {
        let mut min = base.min();
        let mut max = base.max();
        if let Some(morphs) = &self.morphs {
            let morph = morphs.bounds.as_ref()?;
            min += morph.min();
            max += morph.max();
        }
        if !min.is_finite() || !max.is_finite() || min.to_glam().cmpgt(max.to_glam()).any() {
            return None;
        }
        let center = min * 0.5 + max * 0.5;
        let extents = max * 0.5 - min * 0.5;
        for &joint in &self.used_joints {
            let Some(matrix) = self.skin_matrices.get(joint as usize) else {
                continue;
            };
            let (joint_min, joint_max) = transform_bounds(matrix.to_glam(), center.to_glam(), extents.to_glam())?;
            min = min.min(joint_min.to_script());
            max = max.max(joint_max.to_script());
        }
        Some(acacia_core::engine::aabb3d(min.to_glam(), max.to_glam()))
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
