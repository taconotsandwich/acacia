use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Commands, Component, Resource};
use acacia_gpu::{BufferHandle, BufferStore, BufferUsages, GpuDevice};
use acacia_mesh::{generate_normals, generate_tangents, Mesh, SurfaceVertex};
use acacia_render::{MeshFilter, MeshVertexOverrideStore};
use std::collections::{HashMap, HashSet};

use crate::cloth_data::ClothData;

/// CPU and optional GPU render output generated from simulated cloth particles.
#[derive(Clone, Debug, Default, Component)]
pub struct ClothMeshOutput {
    positions: Vec<[f32; 3]>,
    vertex_bytes: Vec<u8>,
    dirty: bool,
}

impl ClothMeshOutput {
    pub fn from_cloth(cloth: &ClothData) -> Self {
        let mut output = Self::default();
        output.sync_from_cloth(cloth);
        output
    }

    pub fn positions(&self) -> &[[f32; 3]] {
        &self.positions
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn has_render_vertices(&self) -> bool {
        !self.vertex_bytes.is_empty()
    }

    pub fn sync_from_cloth(&mut self, cloth: &ClothData) -> bool {
        let positions = cloth
            .particles
            .iter()
            .map(|particle| particle.position.to_array())
            .collect::<Vec<_>>();
        self.sync_from_positions(&positions)
    }

    pub fn sync_from_cloth_and_mesh(&mut self, cloth: &ClothData, mesh: Option<&Mesh>) -> bool {
        let changed_positions = self.sync_from_cloth(cloth);
        let vertex_bytes = mesh
            .and_then(|mesh| build_cloth_vertex_bytes(&self.positions, mesh))
            .unwrap_or_default();
        if self.vertex_bytes == vertex_bytes {
            return changed_positions;
        }
        self.vertex_bytes = vertex_bytes;
        self.dirty = true;
        true
    }

    fn sync_from_positions(&mut self, positions: &[[f32; 3]]) -> bool {
        if self.positions == positions {
            return false;
        }
        self.positions.clear();
        self.positions.extend_from_slice(positions);
        self.dirty = true;
        true
    }

    fn mark_clean(&mut self) {
        self.dirty = false;
    }
}

#[derive(Clone, Copy, Debug)]
struct ClothMeshGpuBuffer {
    handle: BufferHandle,
    capacity: usize,
}

/// GPU vertex buffers backing cloth mesh outputs, keyed by entity.
#[derive(Default)]
pub struct ClothMeshGpuStore {
    buffers: HashMap<Entity, ClothMeshGpuBuffer>,
}

impl Resource for ClothMeshGpuStore {}

impl ClothMeshGpuStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, entity: Entity) -> Option<BufferHandle> {
        self.buffers.get(&entity).map(|entry| entry.handle)
    }

    pub fn upload(
        &mut self,
        entity: Entity,
        output: &mut ClothMeshOutput,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) {
        if output.vertex_bytes.is_empty() {
            self.remove(entity, buffers);
            output.mark_clean();
            return;
        }

        let bytes = &output.vertex_bytes;
        let needs_recreate = self
            .buffers
            .get(&entity)
            .map(|entry| entry.capacity < bytes.len())
            .unwrap_or(true);

        if needs_recreate {
            self.remove(entity, buffers);
            let handle = buffers.create_init(
                gpu,
                "cloth_mesh_output",
                bytes,
                BufferUsages::VERTEX | BufferUsages::COPY_DST,
            );
            self.buffers.insert(
                entity,
                ClothMeshGpuBuffer {
                    handle,
                    capacity: bytes.len(),
                },
            );
            output.mark_clean();
            return;
        }

        if output.is_dirty() {
            let handle = self.buffers[&entity].handle;
            if buffers.write(gpu, handle, 0, bytes).is_err() {
                self.remove(entity, buffers);
                let handle = buffers.create_init(
                    gpu,
                    "cloth_mesh_output",
                    bytes,
                    BufferUsages::VERTEX | BufferUsages::COPY_DST,
                );
                self.buffers.insert(
                    entity,
                    ClothMeshGpuBuffer {
                        handle,
                        capacity: bytes.len(),
                    },
                );
            }
            output.mark_clean();
        }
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
        live_outputs: &HashSet<Entity>,
        buffers: &mut BufferStore,
    ) -> usize {
        let stale = self
            .buffers
            .keys()
            .copied()
            .filter(|entity| !live_outputs.contains(entity))
            .collect::<Vec<_>>();
        let count = stale.len();
        for entity in stale {
            self.remove(entity, buffers);
        }
        count
    }
}

type ClothMeshOutputSyncQuery<'a> = (
    Entity,
    Option<&'a ClothData>,
    Option<&'a MeshFilter>,
    Option<&'a mut ClothMeshOutput>,
);

type ClothMeshOutputUploadQuery<'a> = ClothMeshOutputSyncQuery<'a>;

/// Synchronize simulated particle positions into a render-facing component.
pub fn cloth_mesh_output_sync_system(
    mut items: Query<'_, ClothMeshOutputSyncQuery<'_>>,
    mut commands: Commands<'_>,
) {
    for (entity, cloth, mesh, output) in items.iter_mut() {
        match (cloth, output) {
            (Some(cloth), Some(output)) => {
                let mesh = mesh.and_then(|filter| filter.mesh.get());
                output.sync_from_cloth_and_mesh(cloth, mesh.as_deref());
            }
            (Some(cloth), None) => {
                let mesh = mesh.and_then(|filter| filter.mesh.get());
                let mut output = ClothMeshOutput::from_cloth(cloth);
                output.sync_from_cloth_and_mesh(cloth, mesh.as_deref());
                commands.insert(entity, output);
            }
            (None, Some(_)) => {
                commands.remove::<ClothMeshOutput>(entity);
            }
            (None, None) => {}
        }
    }
}

/// Upload cloth mesh output buffers when GPU resources are available.
pub fn cloth_mesh_output_upload_system(
    mut items: Query<'_, ClothMeshOutputUploadQuery<'_>>,
    gpu: Option<Res<'_, GpuDevice>>,
    buffers: Option<ResMut<'_, BufferStore>>,
    store: Option<ResMut<'_, ClothMeshGpuStore>>,
    overrides: Option<ResMut<'_, MeshVertexOverrideStore>>,
) {
    let (Some(gpu), Some(mut buffers), Some(mut store), Some(mut overrides)) =
        (gpu, buffers, store, overrides)
    else {
        return;
    };
    let mut live_cloths = HashSet::new();

    items.each_mut(|(entity, cloth, mesh, output)| {
        let Some(cloth) = cloth else {
            store.remove(entity, &mut buffers);
            overrides.remove(entity);
            return;
        };
        live_cloths.insert(entity);

        if let Some(output) = output {
            store.upload(entity, output, &gpu, &mut buffers);
        } else {
            let mesh = mesh.and_then(|filter| filter.mesh.get());
            let mut transient = ClothMeshOutput::from_cloth(cloth);
            transient.sync_from_cloth_and_mesh(cloth, mesh.as_deref());
            store.upload(entity, &mut transient, &gpu, &mut buffers);
        }

        match store.get(entity) {
            Some(buffer) => overrides.insert(entity, buffer),
            None => {
                overrides.remove(entity);
            }
        }
    });

    let stale = store
        .buffers
        .keys()
        .copied()
        .filter(|entity| !live_cloths.contains(entity))
        .collect::<Vec<_>>();
    for entity in &stale {
        overrides.remove(*entity);
    }
    store.cleanup_stale(&live_cloths, &mut buffers);
}

fn build_cloth_vertex_bytes(positions: &[[f32; 3]], mesh: &Mesh) -> Option<Vec<u8>> {
    if positions.len() != mesh.positions.len() {
        return None;
    }

    let uvs = if mesh.uvs.len() == positions.len() {
        mesh.uvs.clone()
    } else {
        vec![[0.0, 0.0]; positions.len()]
    };
    let normals = generate_normals(positions, &mesh.indices);
    let tangents = generate_tangents(positions, &normals, &uvs, &mesh.indices);
    if normals.len() != positions.len() || tangents.len() != positions.len() {
        return None;
    }

    let vertices = positions
        .iter()
        .copied()
        .enumerate()
        .map(|(index, position)| SurfaceVertex {
            position,
            normal: normals[index],
            uv: uvs[index],
            color: mesh
                .colors
                .get(index)
                .copied()
                .unwrap_or([1.0, 1.0, 1.0, 1.0]),
            tangent: tangents[index],
        })
        .collect::<Vec<_>>();
    Some(SurfaceVertex::encode(&vertices))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloth_data::ClothParticle;
    use acacia_ecs::{Phase, Schedule, World};
    use acacia_mesh::{BoundingBox, VertexFormat};
    use glam::Vec3;
    use std::sync::OnceLock;

    #[test]
    fn sync_system_adds_mesh_output_component() {
        let mut world = World::new();
        world.register_component::<ClothData>("Cloth3D");
        world.register_component::<ClothMeshOutput>("ClothMeshOutput");
        let entity = world.spawn();
        world.add_component(
            entity,
            ClothData {
                particles: vec![
                    ClothParticle::new(Vec3::new(1.0, 2.0, 3.0), 1.0),
                    ClothParticle::new(Vec3::new(4.0, 5.0, 6.0), 1.0),
                ],
                ..Default::default()
            },
        );

        run_sync_system(&mut world);

        let output = world.get_component::<ClothMeshOutput>(entity).unwrap();
        assert_eq!(output.positions(), &[[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]);
        assert!(output.is_dirty());
    }

    #[test]
    fn sync_system_updates_existing_mesh_output() {
        let mut world = World::new();
        world.register_component::<ClothData>("Cloth3D");
        world.register_component::<ClothMeshOutput>("ClothMeshOutput");
        let entity = world.spawn();
        world.add_component(
            entity,
            ClothData {
                particles: vec![ClothParticle::new(Vec3::ZERO, 1.0)],
                ..Default::default()
            },
        );
        world.add_component(entity, ClothMeshOutput::default());

        world
            .get_component_mut::<ClothData>(entity)
            .unwrap()
            .particles[0]
            .position = Vec3::new(0.0, -1.0, 0.0);
        run_sync_system(&mut world);

        let output = world.get_component::<ClothMeshOutput>(entity).unwrap();
        assert_eq!(output.positions(), &[[0.0, -1.0, 0.0]]);
        assert!(output.is_dirty());
    }

    #[test]
    fn sync_system_removes_output_when_cloth_is_removed() {
        let mut world = World::new();
        world.register_component::<ClothData>("Cloth3D");
        world.register_component::<ClothMeshOutput>("ClothMeshOutput");
        let entity = world.spawn();
        world.add_component(
            entity,
            ClothData {
                particles: vec![ClothParticle::new(Vec3::ZERO, 1.0)],
                ..Default::default()
            },
        );
        run_sync_system(&mut world);
        assert!(world.get_component::<ClothMeshOutput>(entity).is_some());

        world.remove_component::<ClothData>(entity);
        run_sync_system(&mut world);

        assert!(world.get_component::<ClothMeshOutput>(entity).is_none());
    }

    #[test]
    fn gpu_upload_creates_vertex_buffer_and_clears_dirty() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut world = World::new();
        let entity = world.spawn();
        let mut buffers = BufferStore::new();
        let mut store = ClothMeshGpuStore::new();
        let mut output = ClothMeshOutput {
            positions: vec![[1.0, 2.0, 3.0]],
            vertex_bytes: build_cloth_vertex_bytes(&[[1.0, 2.0, 3.0]], &test_mesh()).unwrap(),
            dirty: true,
        };

        store.upload(entity, &mut output, gpu, &mut buffers);

        let handle = store.get(entity).expect("GPU buffer should exist");
        assert!(buffers.get(handle).is_ok());
        assert!(!output.is_dirty());
    }

    #[test]
    fn gpu_store_cleanup_destroys_stale_buffer() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut world = World::new();
        let entity = world.spawn();
        let mut buffers = BufferStore::new();
        let mut store = ClothMeshGpuStore::new();
        let mut output = ClothMeshOutput {
            positions: vec![[1.0, 2.0, 3.0]],
            vertex_bytes: build_cloth_vertex_bytes(&[[1.0, 2.0, 3.0]], &test_mesh()).unwrap(),
            dirty: true,
        };
        store.upload(entity, &mut output, gpu, &mut buffers);
        let handle = store.get(entity).unwrap();

        let removed = store.cleanup_stale(&HashSet::new(), &mut buffers);

        assert_eq!(removed, 1);
        assert!(store.get(entity).is_none());
        assert!(buffers.get(handle).is_err());
    }

    #[test]
    fn cloth_vertex_bytes_always_match_pipeline_layout() {
        let mesh = Mesh {
            positions: vec![[0.0, 0.0, 0.0]],
            normals: Vec::new(),
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0],
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [0.0, 0.0, 0.0],
            },
            vertex_format: VertexFormat::Position,
            lods: Vec::new(),
        };

        let bytes = build_cloth_vertex_bytes(&[[1.0, 2.0, 3.0]], &mesh).unwrap();

        assert_eq!(bytes.len(), 64);
    }

    #[test]
    fn cloth_vertex_bytes_rebuild_deformed_normal_and_tangent_frames() {
        let uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        let mesh = Mesh {
            positions: vec![[0.0; 3]; 3],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            uvs: uvs.clone(),
            uv_sets: vec![uvs],
            colors: vec![[0.25, 0.5, 0.75, 1.0]; 3],
            tangents: vec![[0.0, 1.0, 0.0, -1.0]; 3],
            indices: vec![0, 1, 2],
            bounds: BoundingBox {
                min: [0.0; 3],
                max: [1.0; 3],
            },
            vertex_format: VertexFormat::PositionNormalUv,
            lods: Vec::new(),
        };
        let positions = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];

        let bytes = build_cloth_vertex_bytes(&positions, &mesh).unwrap();

        assert_eq!(bytes.len(), 3 * 64);
        assert_eq!(read_f32(&bytes, 16), -1.0);
        assert_eq!(read_f32(&bytes, 32), 0.25);
        assert_eq!(read_f32(&bytes, 48), 1.0);
        assert_eq!(read_f32(&bytes, 60), 1.0);
    }

    fn read_f32(bytes: &[u8], offset: usize) -> f32 {
        f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
    }

    fn run_sync_system(world: &mut World) {
        let mut schedule = Schedule::new();
        schedule.add_system(Phase::PreRender, cloth_mesh_output_sync_system);
        schedule.run_once(world);
    }

    fn try_init_gpu() -> Option<&'static GpuDevice> {
        static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
        GPU.get_or_init(|| match GpuDevice::new(None) {
            Ok(device) => {
                extern "C" {
                    fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                    fn _exit(status: std::ffi::c_int) -> !;
                }
                extern "C" fn destroy_gpu() {
                    if let Some(Some(dev)) = GPU.get() {
                        let _ = dev.poll_and_destroy();
                    }
                    unsafe { _exit(0) }
                }
                unsafe {
                    atexit(destroy_gpu);
                }
                Some(device)
            }
            Err(_) => {
                eprintln!("skipping GPU cloth output test: no adapter available");
                None
            }
        })
        .as_ref()
    }

    fn test_mesh() -> Mesh {
        let uvs = vec![[0.5, 0.5]];
        Mesh {
            positions: vec![[0.0, 0.0, 0.0]],
            normals: vec![[0.0, 1.0, 0.0]],
            uvs: uvs.clone(),
            uv_sets: vec![uvs],
            colors: Vec::new(),
            tangents: vec![[1.0, 0.0, 0.0, 1.0]],
            indices: vec![0],
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [0.0, 0.0, 0.0],
            },
            vertex_format: VertexFormat::PositionNormalUv,
            lods: Vec::new(),
        }
    }
}
