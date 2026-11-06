use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Commands, Component, IncludeInactive, Resource};
use acacia_gpu::{BufferHandle, BufferStore, BufferUsages, GpuDevice};
use acacia_mesh::{Mesh, SurfaceVertex, generate_normals, generate_tangents};
use acacia_render3d::{MeshFilter3D, MeshVertexOverrideStore};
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
    Option<&'a MeshFilter3D>,
    Option<&'a mut ClothMeshOutput>,
);

type ClothMeshOutputUploadQuery<'a> = (
    Entity,
    &'a ClothData,
    Option<&'a MeshFilter3D>,
    Option<&'a mut ClothMeshOutput>,
);

/// Synchronize simulated particle positions into a render-facing component.
pub fn cloth_mesh_output_sync_system(
    mut items: Query<'_, ClothMeshOutputSyncQuery<'_>, Active>,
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
    mut items: Query<'_, ClothMeshOutputUploadQuery<'_>, IncludeInactive>,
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

    items.each_mut(|(activity, (entity, cloth, mesh, output))| {
        // A disabled cloth, or one on an inactive entity, keeps its buffers
        // resident but uploads nothing and stops deforming the mesh. A
        // removed cloth is not visited and is released as stale below.
        live_cloths.insert(entity);
        if !activity.is_active() {
            overrides.remove(entity);
            return;
        }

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
            lightmap_uv: mesh
                .lightmap_uvs()
                .and_then(|uvs| uvs.get(index))
                .copied()
                .unwrap_or([0.0; 2]),
        })
        .collect::<Vec<_>>();
    Some(SurfaceVertex::encode(&vertices))
}

#[cfg(test)]
#[path = "tests/mesh_output/mod.rs"]
mod tests;
