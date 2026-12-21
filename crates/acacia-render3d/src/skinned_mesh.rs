use std::sync::Arc;

use acacia_core::{Aabb3D, SkinInfluence};
use acacia_ecs::Component;
use glam::Mat4;

mod bounds;
mod feature;
mod gpu;
mod inputs;
mod morph;
mod pipeline;
mod position_stream;
mod shared;
mod static_morph;
mod topology;

pub use feature::{AcaciaSkinnedMeshDeformFeature, SKINNED_DEFORMATION_READY, depend_on_skinned_deformation};
pub use gpu::SkinnedMeshGpuStore;
pub use morph::{MorphTargetDeltas, MorphTargetSet, MorphTargetSource, MorphWeight};
pub use pipeline::{SkinnedMeshDeformerGpu, SkinnedMeshPipelineError};

/// Marks an entity as a skinned mesh and carries deformation inputs.
///
/// Mesh asset selection still comes from `MeshFilter`; material, visibility,
/// sorting, and shadow flags still come from the companion `MeshRenderer`.
///
/// Every field is a per-frame skinning input the animation systems recompute,
/// so the component authors as a bare marker: its authored table is empty.
#[derive(Debug, Clone, Default, acacia_node::NodeComponent, Component)]
#[node_component(
    key = "acacia.render3d.SkinnedMeshRenderer",
    icon = acacia_node::EditorIcons::IDENTIFICATION,
    category = Rendering,
    dimension = Requires3D
)]
#[component(enableable)]
pub struct SkinnedMeshRenderer {
    #[node_component(skip)]
    skin_matrices: Vec<Mat4>,
    #[node_component(skip)]
    influences: Vec<SkinInfluence>,
    #[node_component(skip)]
    used_joints: Vec<u16>,
    #[node_component(skip)]
    morphs: Option<RendererMorphs>,
    #[node_component(skip)]
    geometry_revision: u64,
    #[node_component(skip)]
    skin_matrices_revision: u64,
    #[node_component(skip)]
    influences_revision: u64,
    #[node_component(skip)]
    morph_revision: u64,
}

impl SkinnedMeshRenderer {
    pub fn skin_matrices(&self) -> &[Mat4] {
        &self.skin_matrices
    }

    pub fn influences(&self) -> &[SkinInfluence] {
        &self.influences
    }

    /// The morph asset the GPU sums active targets from.
    pub(crate) fn morph_targets_internal(&self) -> Option<&Arc<MorphTargetSet>> {
        self.morphs.as_ref().map(|morphs| &morphs.targets)
    }

    /// Active targets in target order, each with its weight.
    pub(crate) fn morph_weights_internal(&self) -> &[MorphWeight] {
        self.morphs.as_ref().map_or(&[], |morphs| morphs.weights.as_slice())
    }

    pub(crate) const fn geometry_revision_internal(&self) -> u64 {
        self.geometry_revision
    }

    pub(crate) fn skin_matrices_revision(&self) -> u64 {
        self.skin_matrices_revision
    }

    pub(crate) fn influences_revision(&self) -> u64 {
        self.influences_revision
    }

    /// Revision of the morph targets and weights published to GPU deformation.
    pub(crate) const fn morph_revision_internal(&self) -> u64 {
        self.morph_revision
    }

    pub fn set_skinning(&mut self, skin_matrices: Vec<Mat4>, influences: Vec<SkinInfluence>) {
        let skin_matrices_changed = self.skin_matrices != skin_matrices;
        let influences_changed = self.influences != influences;
        let output_changed =
            influences_changed || used_skin_matrices_changed(&self.skin_matrices, &skin_matrices, &self.used_joints);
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
        let output_changed = used_skin_matrices_changed(&self.skin_matrices, &skin_matrices, &self.used_joints);
        self.skin_matrices = skin_matrices;
        if skin_matrices_changed {
            advance_revision(&mut self.skin_matrices_revision);
        }
        if output_changed {
            self.advance_geometry_revision();
        }
    }

    pub fn set_skin_influences(&mut self, influences: Vec<SkinInfluence>) {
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

    /// Renders `weights` of `targets`; an empty list clears the morphs.
    pub(crate) fn set_morphs_internal(&mut self, targets: Arc<MorphTargetSet>, weights: Vec<MorphWeight>) {
        if weights.is_empty() {
            self.clear_morphs();
            return;
        }
        if self
            .morphs
            .as_ref()
            .is_some_and(|morphs| Arc::ptr_eq(&morphs.targets, &targets) && morphs.weights == weights)
        {
            return;
        }
        let bounds = targets.delta_bounds(&weights);
        self.morphs = Some(RendererMorphs {
            targets,
            weights,
            bounds,
        });
        advance_revision(&mut self.morph_revision);
        self.advance_geometry_revision();
    }

    pub fn clear_morphs(&mut self) {
        if self.morphs.take().is_none() {
            return;
        }
        advance_revision(&mut self.morph_revision);
        self.advance_geometry_revision();
    }

    fn advance_geometry_revision(&mut self) {
        self.geometry_revision = self.geometry_revision.wrapping_add(1);
    }
}

/// Active morph targets and the delta box their weighted sum stays in.
#[derive(Debug, Clone)]
struct RendererMorphs {
    targets: Arc<MorphTargetSet>,
    weights: Vec<MorphWeight>,
    bounds: Option<Aabb3D>,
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
        .flat_map(|influence| {
            acacia_core::engine::skin_influence_joints(influence)
                .into_iter()
                .zip(acacia_core::engine::skin_influence_weights(influence))
        })
        .filter_map(|(joint, weight)| (weight.is_finite() && weight > 0.0).then_some(joint))
        .collect::<Vec<_>>();
    joints.sort_unstable();
    joints.dedup();
    joints
}

#[cfg(test)]
#[path = "tests/skinned_mesh/mod.rs"]
mod tests;
