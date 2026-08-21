use std::collections::{HashMap, HashSet};

use acacia_core::{Entity, Resource};
use acacia_ecs::Component;
use acacia_gpu::{BufferHandle, BufferStore, BufferUsages, GpuDevice};
use acacia_mesh::{orthonormalize_tangent, Mesh, VertexFormat, SURFACE_VERTEX_STRIDE};
use glam::{Mat4, Vec3};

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
    pub skin_matrices: Vec<Mat4>,
    #[node_component(skip)]
    pub influences: Vec<SkinInfluence>,
    #[node_component(skip)]
    pub morph_position_deltas: Vec<[f32; 3]>,
    #[node_component(skip)]
    pub morph_normal_deltas: Vec<[f32; 3]>,
}

impl Component for SkinnedMeshRenderer3D {
    fn name() -> &'static str {
        "SkinnedMeshRenderer3D"
    }
}

impl SkinnedMeshRenderer3D {
    pub fn build_vertex_bytes(&self, mesh: &Mesh) -> Option<Vec<u8>> {
        let vertex_count = mesh.positions.len();
        if self.skin_matrices.is_empty() || self.influences.len() != vertex_count {
            return None;
        }
        if matches!(
            mesh.vertex_format,
            VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
        ) && mesh.normals.len() != vertex_count
        {
            return None;
        }
        if mesh.vertex_format == VertexFormat::PositionNormalUv && mesh.uvs.len() != vertex_count {
            return None;
        }
        let tangents = if mesh.vertex_format == VertexFormat::PositionNormalUv {
            let tangents = mesh.resolved_tangents();
            if tangents.len() != vertex_count {
                return None;
            }
            tangents
        } else {
            Vec::new()
        };

        let stride = match mesh.vertex_format {
            VertexFormat::Position => 12,
            VertexFormat::PositionNormal => 24,
            VertexFormat::PositionNormalUv => SURFACE_VERTEX_STRIDE as usize,
        };
        let mut bytes = Vec::with_capacity(vertex_count * stride);
        for (index, influence) in self.influences.iter().copied().enumerate() {
            let base_position =
                apply_delta(mesh.positions[index], &self.morph_position_deltas, index);
            let position = skin_position(
                Vec3::from_array(base_position),
                influence,
                &self.skin_matrices,
            )?;
            push_f32x3(&mut bytes, position.to_array());

            let mut skinned_normal = None;
            if matches!(
                mesh.vertex_format,
                VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
            ) {
                let normal = apply_delta(mesh.normals[index], &self.morph_normal_deltas, index);
                let normal = skin_normal(Vec3::from_array(normal), influence, &self.skin_matrices)?;
                push_f32x3(&mut bytes, normal.to_array());
                skinned_normal = Some(normal);
            }
            if mesh.vertex_format == VertexFormat::PositionNormalUv {
                push_f32x2(&mut bytes, mesh.uvs[index]);
                push_f32x4(
                    &mut bytes,
                    mesh.colors
                        .get(index)
                        .copied()
                        .unwrap_or([1.0, 1.0, 1.0, 1.0]),
                );
                let source_tangent = tangents[index];
                let tangent = skin_normal(
                    Vec3::from_array([source_tangent[0], source_tangent[1], source_tangent[2]]),
                    influence,
                    &self.skin_matrices,
                )?;
                let tangent = orthonormalize_tangent(
                    skinned_normal?.to_array(),
                    [tangent.x, tangent.y, tangent.z, source_tangent[3]],
                );
                push_f32x4(&mut bytes, tangent);
            }
        }

        Some(bytes)
    }
}

#[derive(Clone, Copy, Debug)]
struct SkinnedMeshGpuBuffer {
    handle: BufferHandle,
    capacity: usize,
}

/// Per-entity GPU vertex buffers produced by skinned mesh rendering.
pub struct SkinnedMeshGpuStore {
    buffers: HashMap<Entity, SkinnedMeshGpuBuffer>,
}

impl Resource for SkinnedMeshGpuStore {}

impl SkinnedMeshGpuStore {
    pub fn new() -> Self {
        Self {
            buffers: HashMap::new(),
        }
    }

    pub fn upload(
        &mut self,
        entity: Entity,
        vertex_bytes: &[u8],
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<BufferHandle> {
        if vertex_bytes.is_empty() {
            self.remove(entity, buffers);
            return None;
        }

        let needs_recreate = self
            .buffers
            .get(&entity)
            .map(|entry| entry.capacity < vertex_bytes.len())
            .unwrap_or(true);
        if needs_recreate {
            self.remove(entity, buffers);
            let handle = buffers.create_init(
                gpu,
                "skinned_mesh_vertices",
                vertex_bytes,
                BufferUsages::VERTEX | BufferUsages::COPY_DST,
            );
            self.buffers.insert(
                entity,
                SkinnedMeshGpuBuffer {
                    handle,
                    capacity: vertex_bytes.len(),
                },
            );
            return Some(handle);
        }

        let handle = self.buffers[&entity].handle;
        if buffers.write(gpu, handle, 0, vertex_bytes).is_err() {
            self.remove(entity, buffers);
            let handle = buffers.create_init(
                gpu,
                "skinned_mesh_vertices",
                vertex_bytes,
                BufferUsages::VERTEX | BufferUsages::COPY_DST,
            );
            self.buffers.insert(
                entity,
                SkinnedMeshGpuBuffer {
                    handle,
                    capacity: vertex_bytes.len(),
                },
            );
            return Some(handle);
        }

        Some(handle)
    }

    pub fn remove(&mut self, entity: Entity, buffers: &mut BufferStore) -> bool {
        let Some(entry) = self.buffers.remove(&entity) else {
            return false;
        };
        let _ = buffers.destroy(entry.handle);
        true
    }

    pub fn cleanup_stale(
        &mut self,
        live_entities: &HashSet<Entity>,
        buffers: &mut BufferStore,
    ) -> usize {
        let stale = self
            .buffers
            .keys()
            .copied()
            .filter(|entity| !live_entities.contains(entity))
            .collect::<Vec<_>>();
        let count = stale.len();
        for entity in stale {
            self.remove(entity, buffers);
        }
        count
    }

    pub fn get(&self, entity: Entity) -> Option<BufferHandle> {
        self.buffers.get(&entity).map(|entry| entry.handle)
    }

    pub fn len(&self) -> usize {
        self.buffers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buffers.is_empty()
    }
}

impl Default for SkinnedMeshGpuStore {
    fn default() -> Self {
        Self::new()
    }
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

fn push_f32x3(bytes: &mut Vec<u8>, values: [f32; 3]) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

fn push_f32x2(bytes: &mut Vec<u8>, values: [f32; 2]) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

fn push_f32x4(bytes: &mut Vec<u8>, values: [f32; 4]) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

#[cfg(test)]
#[path = "tests/skinned_mesh/mod.rs"]
mod tests;
