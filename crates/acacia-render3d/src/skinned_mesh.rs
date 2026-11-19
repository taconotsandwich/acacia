use acacia_ecs::Component;
use glam::Mat4;

mod bounds;
mod feature;
mod gpu;
mod pipeline;

pub use feature::{
    SKINNED_DEFORMATION_READY, SkinnedMeshDeformFeature, depend_on_skinned_deformation,
};
pub use gpu::SkinnedMeshGpuStore;
pub use pipeline::SkinnedMeshDeformerGpu;

/// Four-bone influence data for one skinned vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkinInfluence {
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

impl Default for SkinInfluence {
    fn default() -> Self {
        Self {
            joints: [0; 4],
            weights: [0.0; 4],
        }
    }
}

/// Marks an entity as a skinned mesh and carries deformation inputs.
///
/// Mesh asset selection still comes from `MeshFilter3D`; material, visibility,
/// sorting, and shadow flags still come from the companion `MeshRenderer3D`.
///
/// Every field is a per-frame skinning input the animation systems recompute,
/// so the component authors as a bare marker: its authored table is empty.
#[derive(Debug, Clone, Default, acacia_node::NodeComponent, Component)]
#[node_component(
    key = "acacia.render3d.SkinnedMeshRenderer3D",
    icon = acacia_node::EditorIcons::IDENTIFICATION,
    category = Rendering,
    dimension = Requires3D
)]
#[component(enableable)]
pub struct SkinnedMeshRenderer3D {
    #[node_component(skip)]
    skin_matrices: Vec<Mat4>,
    #[node_component(skip)]
    influences: Vec<SkinInfluence>,
    #[node_component(skip)]
    used_joints: Vec<u16>,
    #[node_component(skip)]
    morph_position_deltas: Vec<[f32; 3]>,
    #[node_component(skip)]
    morph_position_bounds: Option<acacia_mesh::BoundingBox>,
    #[node_component(skip)]
    morph_normal_deltas: Vec<[f32; 3]>,
    #[node_component(skip)]
    geometry_revision: u64,
    #[node_component(skip)]
    skin_matrices_revision: u64,
    #[node_component(skip)]
    influences_revision: u64,
    #[node_component(skip)]
    morph_revision: u64,
}

impl SkinnedMeshRenderer3D {
    pub fn skin_matrices(&self) -> &[Mat4] {
        &self.skin_matrices
    }

    pub fn influences(&self) -> &[SkinInfluence] {
        &self.influences
    }

    pub fn morph_position_deltas(&self) -> &[[f32; 3]] {
        &self.morph_position_deltas
    }

    pub fn morph_normal_deltas(&self) -> &[[f32; 3]] {
        &self.morph_normal_deltas
    }

    pub fn geometry_revision(&self) -> u64 {
        self.geometry_revision
    }

    pub(crate) fn skin_matrices_revision(&self) -> u64 {
        self.skin_matrices_revision
    }

    pub(crate) fn influences_revision(&self) -> u64 {
        self.influences_revision
    }

    /// Revision of the accumulated morph-delta input published to GPU deformation.
    pub fn morph_revision(&self) -> u64 {
        self.morph_revision
    }

    pub fn set_skinning(&mut self, skin_matrices: Vec<Mat4>, influences: Vec<SkinInfluence>) {
        let skin_matrices_changed = self.skin_matrices != skin_matrices;
        let influences_changed = self.influences != influences;
        let output_changed = influences_changed
            || used_skin_matrices_changed(&self.skin_matrices, &skin_matrices, &self.used_joints);
        self.skin_matrices = skin_matrices;
        if skin_matrices_changed {
            advance_revision(&mut self.skin_matrices_revision);
        }
        if influences_changed {
            self.used_joints = collect_used_joints(&influences);
            advance_revision(&mut self.influences_revision);
        }
        self.influences = influences;
        if output_changed {
            self.advance_geometry_revision();
        }
    }

    pub fn set_skin_matrices(&mut self, skin_matrices: Vec<Mat4>) {
        let skin_matrices_changed = self.skin_matrices != skin_matrices;
        let output_changed =
            used_skin_matrices_changed(&self.skin_matrices, &skin_matrices, &self.used_joints);
        self.skin_matrices = skin_matrices;
        if skin_matrices_changed {
            advance_revision(&mut self.skin_matrices_revision);
        }
        if output_changed {
            self.advance_geometry_revision();
        }
    }

    pub fn set_influences(&mut self, influences: Vec<SkinInfluence>) {
        if self.influences == influences {
            return;
        }
        self.used_joints = collect_used_joints(&influences);
        self.influences = influences;
        advance_revision(&mut self.influences_revision);
        self.advance_geometry_revision();
    }

    pub fn clear_skinning(&mut self) {
        if self.skin_matrices.is_empty() && self.influences.is_empty() {
            return;
        }
        if !self.skin_matrices.is_empty() {
            self.skin_matrices.clear();
            advance_revision(&mut self.skin_matrices_revision);
        }
        if !self.influences.is_empty() {
            self.influences.clear();
            advance_revision(&mut self.influences_revision);
        }
        self.used_joints.clear();
        self.advance_geometry_revision();
    }

    pub fn set_morph_deltas(
        &mut self,
        position_deltas: Vec<[f32; 3]>,
        normal_deltas: Vec<[f32; 3]>,
    ) {
        if self.morph_position_deltas == position_deltas
            && self.morph_normal_deltas == normal_deltas
        {
            return;
        }
        self.morph_position_bounds = bounds::morph_bounds(&position_deltas);
        self.morph_position_deltas = position_deltas;
        self.morph_normal_deltas = normal_deltas;
        advance_revision(&mut self.morph_revision);
        self.advance_geometry_revision();
    }

    pub fn clear_morph_deltas(&mut self) {
        if self.morph_position_deltas.is_empty() && self.morph_normal_deltas.is_empty() {
            return;
        }
        self.morph_position_deltas.clear();
        self.morph_position_bounds = None;
        self.morph_normal_deltas.clear();
        advance_revision(&mut self.morph_revision);
        self.advance_geometry_revision();
    }

    fn advance_geometry_revision(&mut self) {
        self.geometry_revision = self.geometry_revision.wrapping_add(1);
    }
}

fn advance_revision(revision: &mut u64) {
    *revision = revision.wrapping_add(1);
}

fn used_skin_matrices_changed(previous: &[Mat4], current: &[Mat4], used_joints: &[u16]) -> bool {
    used_joints
        .iter()
        .any(|&joint| previous.get(joint as usize) != current.get(joint as usize))
}

fn collect_used_joints(influences: &[SkinInfluence]) -> Vec<u16> {
    let mut joints = influences
        .iter()
        .flat_map(|influence| influence.joints.into_iter().zip(influence.weights))
        .filter_map(|(joint, weight)| (weight.is_finite() && weight > 0.0).then_some(joint))
        .collect::<Vec<_>>();
    joints.sort_unstable();
    joints.dedup();
    joints
}

#[cfg(test)]
#[path = "tests/skinned_mesh/mod.rs"]
mod tests;
