use acacia_ecs::Component;
use acacia_mesh::{orthonormalize_tangent, Mesh, SurfaceVertex, VertexFormat};
use glam::{Mat4, Vec3};

mod feature;
mod gpu;
mod pipeline;

pub use feature::{
    depend_on_skinned_deformation, SkinnedMeshDeformFeature, SKINNED_DEFORMATION_READY,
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

/// Marks an entity as a skinned mesh and carries CPU skinning inputs.
///
/// Mesh asset selection still comes from `MeshFilter3D`; material, visibility,
/// sorting, and shadow flags still come from the companion `MeshRenderer3D`.
///
/// Every field is a per-frame skinning input the animation systems recompute,
/// so the component authors as a bare marker: its authored table is empty.
#[derive(Debug, Clone, Default, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.render3d.SkinnedMeshRenderer3D",
    category = Rendering,
    dimension = Requires3D
)]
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

impl Component for SkinnedMeshRenderer3D {
    fn name() -> &'static str {
        "SkinnedMeshRenderer3D"
    }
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

    pub(crate) fn morph_revision(&self) -> u64 {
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
        self.morph_normal_deltas.clear();
        advance_revision(&mut self.morph_revision);
        self.advance_geometry_revision();
    }

    fn advance_geometry_revision(&mut self) {
        self.geometry_revision = self.geometry_revision.wrapping_add(1);
    }

    /// Skin this mesh's geometry into canonical `SurfaceVertex` bytes.
    ///
    /// The bytes feed a draw's `vertex_buffer_override`, and that draw still
    /// binds the pipeline layout `Mesh::vertex_buffer_layout` describes, so the
    /// stride here must be the canonical one for every vertex format rather
    /// than the mesh's own authored attribute set.
    pub fn build_vertex_bytes(&self, mesh: &Mesh) -> Option<Vec<u8>> {
        let vertex_count = mesh.positions.len();
        if self.skin_matrices.is_empty() || self.influences.len() != vertex_count {
            return None;
        }
        let has_normals = matches!(
            mesh.vertex_format,
            VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
        );
        if has_normals && mesh.normals.len() != vertex_count {
            return None;
        }
        let has_uvs = mesh.vertex_format == VertexFormat::PositionNormalUv;
        if has_uvs && mesh.uvs.len() != vertex_count {
            return None;
        }
        let tangents = if has_uvs {
            let tangents = mesh.resolved_tangents();
            if tangents.len() != vertex_count {
                return None;
            }
            tangents
        } else {
            Vec::new()
        };

        let mut positions = Vec::with_capacity(vertex_count);
        let mut normals = Vec::with_capacity(if has_normals { vertex_count } else { 0 });
        let mut skinned_tangents = Vec::with_capacity(tangents.len());
        for (index, influence) in self.influences.iter().copied().enumerate() {
            let base_position =
                apply_delta(mesh.positions[index], &self.morph_position_deltas, index);
            let position = skin_position(
                Vec3::from_array(base_position),
                influence,
                &self.skin_matrices,
            )?;
            positions.push(position.to_array());

            if has_normals {
                let normal = apply_delta(mesh.normals[index], &self.morph_normal_deltas, index);
                let normal = skin_normal(Vec3::from_array(normal), influence, &self.skin_matrices)?;
                normals.push(normal.to_array());
            }
            if has_uvs {
                let source = tangents[index];
                let tangent = skin_normal(
                    Vec3::from_array([source[0], source[1], source[2]]),
                    influence,
                    &self.skin_matrices,
                )?;
                skinned_tangents.push([tangent.x, tangent.y, tangent.z, source[3]]);
            }
        }

        // Formats that carry no authored normals get theirs regenerated from
        // the skinned positions, so the deformed surface still lights.
        let mut vertices = mesh.surface_vertices_for_geometry(&positions, &normals);
        for (vertex, tangent) in vertices.iter_mut().zip(skinned_tangents) {
            vertex.tangent = orthonormalize_tangent(vertex.normal, tangent);
        }
        Some(SurfaceVertex::encode(&vertices))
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

fn skin_position(position: Vec3, influence: SkinInfluence, skin_matrices: &[Mat4]) -> Option<Vec3> {
    skin_vec3(position, influence, skin_matrices, true)
}

fn skin_normal(normal: Vec3, influence: SkinInfluence, skin_matrices: &[Mat4]) -> Option<Vec3> {
    let skinned = skin_vec3(normal, influence, skin_matrices, false)?;
    let length_squared = skinned.length_squared();
    if !length_squared.is_finite() || length_squared <= f32::EPSILON {
        return None;
    }
    Some(skinned / length_squared.sqrt())
}

fn skin_vec3(
    value: Vec3,
    influence: SkinInfluence,
    skin_matrices: &[Mat4],
    point: bool,
) -> Option<Vec3> {
    let mut skinned = Vec3::ZERO;
    let mut total_weight = 0.0f32;
    for slot in 0..4 {
        let weight = influence.weights[slot];
        if weight <= 0.0 {
            continue;
        }
        if !weight.is_finite() {
            return None;
        }
        let matrix = *skin_matrices.get(influence.joints[slot] as usize)?;
        let transformed = if point {
            matrix.transform_point3(value)
        } else {
            matrix.transform_vector3(value)
        };
        if !transformed.is_finite() {
            return None;
        }
        skinned += transformed * weight;
        total_weight += weight;
    }

    if total_weight <= f32::EPSILON || !total_weight.is_finite() {
        return None;
    }
    Some(skinned / total_weight)
}

fn apply_delta(base: [f32; 3], deltas: &[[f32; 3]], index: usize) -> [f32; 3] {
    let Some(delta) = deltas.get(index) else {
        return base;
    };
    [base[0] + delta[0], base[1] + delta[1], base[2] + delta[2]]
}

#[cfg(test)]
#[path = "tests/skinned_mesh/mod.rs"]
mod tests;
