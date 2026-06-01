use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

use acacia_app::Time;
use acacia_core::{AssetId, Entity, Resource};
use acacia_ecs::{
    system::param::{Query, Res},
    Component,
};
use acacia_gpu::{BufferHandle, BufferStore, BufferUsages, GpuDevice};
use acacia_loader::Handle;
use acacia_mesh::{Mesh, VertexFormat};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3};

use crate::gpu_mesh::GpuMesh;

/// Identifies a material. Wraps `AssetId` (UUID v4) for stable serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct MaterialId(pub AssetId);

/// References a Mesh asset for rendering.
#[derive(Debug, Clone)]
pub struct MeshFilter {
    pub mesh: Handle<Mesh>,
    /// LOD mesh alternatives, ordered highest to lowest detail.
    /// If empty, only `mesh` is used (no LOD switching).
    pub lod_meshes: Vec<Handle<Mesh>>,
}

impl Component for MeshFilter {
    fn name() -> &'static str {
        "MeshFilter3D"
    }
}

/// Controls how an entity's mesh is rendered.
#[derive(Debug, Clone)]
pub struct MeshRenderer {
    pub material: MaterialId,
    pub enabled: bool,
    pub sort_layer: u8,
    pub sort_order: u16,
    pub casts_shadows: bool,
}

impl Component for MeshRenderer {
    fn name() -> &'static str {
        "MeshRenderer3D"
    }
}

impl Default for MeshRenderer {
    fn default() -> Self {
        Self {
            material: MaterialId(AssetId::new()),
            enabled: true,
            sort_layer: 0,
            sort_order: 0,
            casts_shadows: true,
        }
    }
}

/// Renders a single camera-facing quad at the owning entity's world transform.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BillboardRenderer {
    pub material: MaterialId,
    pub enabled: bool,
    pub size: Vec2,
    pub sort_layer: u8,
    pub sort_order: u16,
}

impl Component for BillboardRenderer {
    fn name() -> &'static str {
        "BillboardRenderer3D"
    }
}

impl Default for BillboardRenderer {
    fn default() -> Self {
        Self {
            material: MaterialId(AssetId::new()),
            enabled: true,
            size: Vec2::ONE,
            sort_layer: 0,
            sort_order: 0,
        }
    }
}

/// A live CPU-simulated particle rendered as a camera-facing quad.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ParticleBillboard {
    pub position: Vec3,
    pub velocity: Vec3,
    pub size: Vec2,
    pub age: f32,
    pub lifetime: f32,
}

impl ParticleBillboard {
    pub fn alive_fraction(self) -> f32 {
        if self.lifetime <= 0.0 {
            return 1.0;
        }
        (self.age / self.lifetime).clamp(0.0, 1.0)
    }
}

/// CPU-emitted 3D particles rendered through the billboard material path.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ParticleSystem {
    pub material: MaterialId,
    pub enabled: bool,
    pub emitting: bool,
    pub looping: bool,
    pub duration: f32,
    pub max_particles: u32,
    pub emission_rate: f32,
    pub start_lifetime: f32,
    pub start_speed: f32,
    pub start_size: Vec2,
    pub gravity: Vec3,
    pub sort_layer: u8,
    pub sort_order: u16,
    #[serde(default = "default_particle_seed")]
    seed: u32,
    #[serde(skip)]
    elapsed: f32,
    #[serde(skip)]
    emission_accumulator: f32,
    #[serde(skip)]
    spawn_cursor: u32,
    #[serde(skip)]
    particles: Vec<ParticleBillboard>,
}

impl Component for ParticleSystem {
    fn name() -> &'static str {
        "ParticleSystem3D"
    }
}

const fn default_particle_seed() -> u32 {
    1
}

impl Default for ParticleSystem {
    fn default() -> Self {
        Self {
            material: MaterialId(AssetId::new()),
            enabled: true,
            emitting: true,
            looping: true,
            duration: 5.0,
            max_particles: 256,
            emission_rate: 16.0,
            start_lifetime: 2.0,
            start_speed: 0.0,
            start_size: Vec2::splat(0.25),
            gravity: Vec3::ZERO,
            sort_layer: 0,
            sort_order: 0,
            seed: 1,
            elapsed: 0.0,
            emission_accumulator: 0.0,
            spawn_cursor: 0,
            particles: Vec::new(),
        }
    }
}

impl ParticleSystem {
    pub fn with_material(material: MaterialId) -> Self {
        Self {
            material,
            ..Default::default()
        }
    }

    pub fn particles(&self) -> &[ParticleBillboard] {
        &self.particles
    }

    pub fn particle_count(&self) -> usize {
        self.particles.len()
    }

    pub fn clear(&mut self) {
        self.particles.clear();
        self.emission_accumulator = 0.0;
    }

    pub fn set_seed(&mut self, seed: u32) {
        self.seed = seed.max(1);
        self.spawn_cursor = 0;
    }

    pub fn emit(&mut self, count: u32) {
        let capacity = self.capacity();
        for _ in 0..count {
            if self.particles.len() >= capacity {
                break;
            }
            self.spawn_particle();
        }
    }

    pub fn update(&mut self, delta_seconds: f32) {
        if !self.enabled {
            return;
        }
        let dt = if delta_seconds.is_finite() {
            delta_seconds.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if dt <= 0.0 {
            return;
        }

        for particle in &mut self.particles {
            particle.age += dt;
            particle.velocity += self.gravity * dt;
            particle.position += particle.velocity * dt;
        }
        self.particles
            .retain(|particle| particle.age < particle.lifetime.max(0.0));

        self.elapsed += dt;
        let within_duration = self.looping || self.elapsed <= self.duration.max(0.0);
        if !self.emitting || !within_duration {
            return;
        }

        let emission_rate = if self.emission_rate.is_finite() {
            self.emission_rate.max(0.0)
        } else {
            0.0
        };
        self.emission_accumulator += emission_rate * dt;
        let capacity = self.capacity();
        while self.emission_accumulator >= 1.0 && self.particles.len() < capacity {
            self.spawn_particle();
            self.emission_accumulator -= 1.0;
        }
    }

    fn capacity(&self) -> usize {
        self.max_particles.max(1) as usize
    }

    fn spawn_particle(&mut self) {
        let lifetime = self.start_lifetime.max(0.001);
        let speed = if self.start_speed.is_finite() {
            self.start_speed.max(0.0)
        } else {
            0.0
        };
        let direction = random_unit_vector(self.seed, self.spawn_cursor);
        self.spawn_cursor = self.spawn_cursor.wrapping_add(1);
        self.particles.push(ParticleBillboard {
            position: Vec3::ZERO,
            velocity: direction * speed,
            size: self.start_size.max(Vec2::splat(0.001)),
            age: 0.0,
            lifetime,
        });
    }
}

/// Advances all native particle systems once per frame.
pub fn particle_system_update(
    mut systems: Query<'_, &'static mut ParticleSystem>,
    time: Option<Res<'_, Time>>,
) {
    let delta_seconds = time.map_or(0.0, |time| time.delta_secs());
    for system in systems.iter_mut() {
        system.update(delta_seconds);
    }
}

fn random_unit_vector(seed: u32, index: u32) -> Vec3 {
    let z = hash01(seed, index.wrapping_mul(2)) * 2.0 - 1.0;
    let angle = hash01(seed, index.wrapping_mul(2).wrapping_add(1)) * TAU;
    let radius = (1.0 - z * z).max(0.0).sqrt();
    Vec3::new(radius * angle.cos(), z, radius * angle.sin())
}

fn hash01(seed: u32, value: u32) -> f32 {
    let mut x = seed ^ value.wrapping_mul(0x9E37_79B9);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x as f32) / (u32::MAX as f32)
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct BillboardVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

/// GPU cache for the shared unit quad used by single billboard renderers.
#[derive(Default)]
pub struct BillboardQuadGpuMesh {
    mesh: Option<GpuMesh>,
}

impl Resource for BillboardQuadGpuMesh {}

impl BillboardQuadGpuMesh {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_or_upload(
        &mut self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<&GpuMesh> {
        if self.mesh.is_none() {
            self.mesh = Some(upload_billboard_mesh(gpu, buffers, &unit_quad_vertices()));
        }
        self.mesh.as_ref()
    }
}

/// Per-system GPU cache for CPU particle billboard meshes.
#[derive(Default)]
pub struct ParticleBillboardMeshStore {
    meshes: HashMap<Entity, GpuMesh>,
}

impl Resource for ParticleBillboardMeshStore {}

impl ParticleBillboardMeshStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(
        &mut self,
        entity: Entity,
        vertices: &[BillboardVertex],
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<GpuMesh> {
        if vertices.is_empty() {
            self.remove(entity, buffers);
            return None;
        }

        self.remove(entity, buffers);
        let mesh = upload_billboard_mesh(gpu, buffers, vertices);
        self.meshes.insert(entity, mesh.clone());
        Some(mesh)
    }

    pub fn cleanup_stale(
        &mut self,
        live_entities: &HashSet<Entity>,
        buffers: &mut BufferStore,
    ) -> usize {
        let stale = self
            .meshes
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

    fn remove(&mut self, entity: Entity, buffers: &mut BufferStore) -> bool {
        let Some(mesh) = self.meshes.remove(&entity) else {
            return false;
        };
        let _ = buffers.destroy(mesh.vertex_buffer);
        let _ = buffers.destroy(mesh.index_buffer);
        true
    }
}

fn unit_quad_vertices() -> [BillboardVertex; 4] {
    [
        BillboardVertex {
            position: [-0.5, -0.5, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 1.0],
        },
        BillboardVertex {
            position: [0.5, -0.5, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 1.0],
        },
        BillboardVertex {
            position: [0.5, 0.5, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 0.0],
        },
        BillboardVertex {
            position: [-0.5, 0.5, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
        },
    ]
}

fn upload_billboard_mesh(
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    vertices: &[BillboardVertex],
) -> GpuMesh {
    let vertex_buffer = buffers.create_init(
        gpu,
        "billboard_vertex",
        bytemuck::cast_slice(vertices),
        BufferUsages::VERTEX,
    );
    let indices = billboard_indices(vertices.len() / 4);
    let index_buffer = buffers.create_init(
        gpu,
        "billboard_index",
        bytemuck::cast_slice(&indices),
        BufferUsages::INDEX,
    );

    GpuMesh {
        vertex_buffer,
        index_buffer,
        vertex_count: vertices.len() as u32,
        index_count: indices.len() as u32,
        vertex_format: VertexFormat::PositionNormalUv,
    }
}

fn billboard_indices(quad_count: usize) -> Vec<u32> {
    let mut indices = Vec::with_capacity(quad_count * 6);
    for quad in 0..quad_count as u32 {
        let base = quad * 4;
        indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 3, base]);
    }
    indices
}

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
/// Mesh asset selection still comes from `MeshFilter`; material, visibility,
/// sorting, and shadow flags still come from the companion `MeshRenderer`.
#[derive(Debug, Clone)]
pub struct SkinnedMeshRenderer {
    pub skin_matrices: Vec<Mat4>,
    pub influences: Vec<SkinInfluence>,
    pub morph_position_deltas: Vec<[f32; 3]>,
    pub morph_normal_deltas: Vec<[f32; 3]>,
}

impl Component for SkinnedMeshRenderer {
    fn name() -> &'static str {
        "SkinnedMeshRenderer3D"
    }
}

impl SkinnedMeshRenderer {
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

        let stride = match mesh.vertex_format {
            VertexFormat::Position => 12,
            VertexFormat::PositionNormal => 24,
            VertexFormat::PositionNormalUv => 48,
        };
        let mut bytes = Vec::with_capacity(vertex_count * stride);
        for index in 0..vertex_count {
            let influence = self.influences[index];
            let base_position =
                apply_delta(mesh.positions[index], &self.morph_position_deltas, index);
            let position = skin_position(
                Vec3::from_array(base_position),
                influence,
                &self.skin_matrices,
            )?;
            push_f32x3(&mut bytes, position.to_array());

            if matches!(
                mesh.vertex_format,
                VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
            ) {
                let normal = apply_delta(mesh.normals[index], &self.morph_normal_deltas, index);
                let normal = skin_normal(Vec3::from_array(normal), influence, &self.skin_matrices)?;
                push_f32x3(&mut bytes, normal.to_array());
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
            }
        }

        Some(bytes)
    }
}

impl Default for SkinnedMeshRenderer {
    fn default() -> Self {
        Self {
            skin_matrices: Vec::new(),
            influences: Vec::new(),
            morph_position_deltas: Vec::new(),
            morph_normal_deltas: Vec::new(),
        }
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
mod tests {
    use super::*;
    use acacia_mesh::BoundingBox;

    fn test_mesh() -> Mesh {
        let uvs = vec![[0.0, 0.0], [1.0, 0.0]];
        Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            normals: vec![[0.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
            uvs: uvs.clone(),
            uv_sets: vec![uvs],
            colors: vec![[0.25, 0.5, 0.75, 1.0], [1.0, 0.75, 0.5, 1.0]],
            tangents: vec![[1.0, 0.0, 0.0, 1.0]; 2],
            indices: vec![0, 1],
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [1.0, 0.0, 0.0],
            },
            vertex_format: VertexFormat::PositionNormalUv,
        }
    }

    fn read_f32(bytes: &[u8], offset: usize) -> f32 {
        f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
    }

    #[test]
    fn component_names_match_3d_public_api() {
        assert_eq!(MeshFilter::name(), "MeshFilter3D");
        assert_eq!(MeshRenderer::name(), "MeshRenderer3D");
        assert_eq!(BillboardRenderer::name(), "BillboardRenderer3D");
        assert_eq!(ParticleSystem::name(), "ParticleSystem3D");
        assert_eq!(SkinnedMeshRenderer::name(), "SkinnedMeshRenderer3D");
    }

    #[test]
    fn skinned_mesh_renderer_builds_vertex_bytes_from_skin_matrices() {
        let renderer = SkinnedMeshRenderer {
            skin_matrices: vec![Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0))],
            influences: vec![
                SkinInfluence {
                    joints: [0, 0, 0, 0],
                    weights: [1.0, 0.0, 0.0, 0.0],
                },
                SkinInfluence {
                    joints: [0, 0, 0, 0],
                    weights: [1.0, 0.0, 0.0, 0.0],
                },
            ],
            morph_position_deltas: Vec::new(),
            morph_normal_deltas: Vec::new(),
        };

        let bytes = renderer.build_vertex_bytes(&test_mesh()).unwrap();

        assert_eq!(bytes.len(), 96);
        assert_eq!(read_f32(&bytes, 0), 2.0);
        assert_eq!(read_f32(&bytes, 48), 3.0);
        assert_eq!(read_f32(&bytes, 12), 0.0);
        assert_eq!(read_f32(&bytes, 16), 1.0);
        assert_eq!(read_f32(&bytes, 24), 0.0);
        assert_eq!(read_f32(&bytes, 28), 0.0);
        assert_eq!(read_f32(&bytes, 32), 0.25);
        assert_eq!(read_f32(&bytes, 36), 0.5);
        assert_eq!(read_f32(&bytes, 40), 0.75);
        assert_eq!(read_f32(&bytes, 44), 1.0);
    }

    #[test]
    fn skinned_mesh_renderer_applies_morph_deltas_before_skinning() {
        let renderer = SkinnedMeshRenderer {
            skin_matrices: vec![Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0))],
            influences: vec![
                SkinInfluence {
                    joints: [0, 0, 0, 0],
                    weights: [1.0, 0.0, 0.0, 0.0],
                },
                SkinInfluence {
                    joints: [0, 0, 0, 0],
                    weights: [1.0, 0.0, 0.0, 0.0],
                },
            ],
            morph_position_deltas: vec![[0.25, 0.0, 0.0], [0.0, 0.5, 0.0]],
            morph_normal_deltas: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        };

        let bytes = renderer.build_vertex_bytes(&test_mesh()).unwrap();

        assert_eq!(read_f32(&bytes, 0), 2.25);
        assert_eq!(read_f32(&bytes, 48), 3.0);
        assert_eq!(read_f32(&bytes, 52), 0.5);
        assert!((read_f32(&bytes, 64) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
        assert!((read_f32(&bytes, 68) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
    }

    #[test]
    fn skinned_mesh_renderer_rejects_missing_vertex_influences() {
        let renderer = SkinnedMeshRenderer {
            skin_matrices: vec![Mat4::IDENTITY],
            influences: vec![SkinInfluence {
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            }],
            morph_position_deltas: Vec::new(),
            morph_normal_deltas: Vec::new(),
        };

        assert!(renderer.build_vertex_bytes(&test_mesh()).is_none());
    }

    #[test]
    fn skinned_mesh_renderer_rejects_zero_weight_vertices() {
        let renderer = SkinnedMeshRenderer {
            skin_matrices: vec![Mat4::IDENTITY],
            influences: vec![SkinInfluence::default(); 2],
            morph_position_deltas: Vec::new(),
            morph_normal_deltas: Vec::new(),
        };

        assert!(renderer.build_vertex_bytes(&test_mesh()).is_none());
    }

    #[test]
    fn particle_system_emits_and_expires_particles() {
        let mut system = ParticleSystem {
            emission_rate: 10.0,
            start_lifetime: 0.25,
            start_speed: 1.0,
            max_particles: 8,
            ..Default::default()
        };

        system.update(0.2);
        assert_eq!(system.particle_count(), 2);

        system.emitting = false;
        system.update(0.3);
        assert_eq!(system.particle_count(), 0);
    }

    #[test]
    fn particle_system_honors_capacity() {
        let mut system = ParticleSystem {
            emission_rate: 100.0,
            max_particles: 3,
            ..Default::default()
        };

        system.update(1.0);
        assert_eq!(system.particle_count(), 3);
    }

    #[test]
    fn billboard_indices_expand_per_quad() {
        assert_eq!(
            billboard_indices(2),
            vec![0, 1, 2, 2, 3, 0, 4, 5, 6, 6, 7, 4]
        );
    }
}
