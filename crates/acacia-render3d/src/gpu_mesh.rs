use std::collections::HashMap;

use acacia_core::{AssetId, Entity};
use acacia_ecs::{
    system::param::{EventReader, ResMut},
    Resource,
};
use acacia_gpu::{BufferHandle, BufferStore, GpuDevice};
use acacia_loader::{AssetEvent, Handle, HandleState};
use acacia_mesh::{Mesh, VertexFormat};

/// GPU-side mesh data: vertex buffer, index buffer, and counts.
#[derive(Debug, Clone)]
pub struct GpuMesh {
    pub vertex_buffer: BufferHandle,
    pub index_buffer: BufferHandle,
    pub vertex_count: u32,
    pub index_count: u32,
    pub vertex_format: VertexFormat,
    /// The mesh's lightmap UVs as a vertex stream of their own, one
    /// `[f32; 2]` per vertex, when it has them. Kept out of `vertex_buffer`
    /// so a mesh without a lightmap pays nothing for one.
    pub lightmap_uv_buffer: Option<BufferHandle>,
}

/// ECS resource that caches GPU-uploaded meshes. Lazily uploads on first use.
pub struct MeshGpuStore {
    meshes: HashMap<AssetId, GpuMesh>,
    stale_ids_scratch: Vec<AssetId>,
}

impl Resource for MeshGpuStore {}

impl MeshGpuStore {
    pub fn new() -> Self {
        Self {
            meshes: HashMap::new(),
            stale_ids_scratch: Vec::new(),
        }
    }

    /// Get or upload a mesh to the GPU. Returns None if the asset handle
    /// is not yet loaded.
    pub fn get_or_upload(
        &mut self,
        handle: &Handle<Mesh>,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<&GpuMesh> {
        let id = handle.id();
        if handle.state() != HandleState::Loaded {
            return None;
        }

        if self.meshes.contains_key(&id) {
            return self.meshes.get(&id);
        }

        let mesh = handle.get()?;
        let vertex_data = mesh.interleaved_vertex_data();
        let index_data = bytemuck::cast_slice::<u32, u8>(&mesh.indices);

        // COPY_SRC lets the GPU-driven unlit batch builder copy this mesh's
        // geometry into its unified vertex/index buffers via
        // `copy_buffer_to_buffer` (no CPU round-trip). It is additive: the
        // legacy draw path still binds these buffers as VERTEX/INDEX directly.
        let vertex_buffer = buffers.create_init(
            gpu,
            "mesh_vertex",
            &vertex_data,
            acacia_gpu::BufferUsages::VERTEX
                | acacia_gpu::BufferUsages::STORAGE
                | acacia_gpu::BufferUsages::COPY_SRC,
        );

        let index_buffer = buffers.create_init(
            gpu,
            "mesh_index",
            index_data,
            acacia_gpu::BufferUsages::INDEX | acacia_gpu::BufferUsages::COPY_SRC,
        );

        let lightmap_uv_buffer = mesh.lightmap_uvs().map(|uvs| {
            buffers.create_init(
                gpu,
                "mesh_lightmap_uv",
                bytemuck::cast_slice(uvs),
                acacia_gpu::BufferUsages::VERTEX | acacia_gpu::BufferUsages::COPY_SRC,
            )
        });

        let gpu_mesh = GpuMesh {
            vertex_buffer,
            index_buffer,
            vertex_count: mesh.vertex_count() as u32,
            index_count: mesh.index_count() as u32,
            vertex_format: mesh.vertex_format,
            lightmap_uv_buffer,
        };

        self.meshes.insert(id, gpu_mesh);
        self.meshes.get(&id)
    }

    /// Remove a mesh from the GPU cache and destroy its buffers.
    pub fn remove(&mut self, id: AssetId, buffers: &mut BufferStore) -> bool {
        if let Some(gpu_mesh) = self.meshes.remove(&id) {
            let _ = buffers.destroy(gpu_mesh.vertex_buffer);
            let _ = buffers.destroy(gpu_mesh.index_buffer);
            if let Some(buffer) = gpu_mesh.lightmap_uv_buffer {
                let _ = buffers.destroy(buffer);
            }
            true
        } else {
            false
        }
    }

    /// Get a cached GPU mesh by asset ID, without uploading.
    pub fn get(&self, id: AssetId) -> Option<&GpuMesh> {
        self.meshes.get(&id)
    }

    /// Invalidate cached meshes for asset lifecycle events.
    ///
    /// Reloaded, unloaded, and removed assets must be uploaded again on their
    /// next use so draw calls cannot retain stale GPU buffers.
    pub fn invalidate_asset_events(
        &mut self,
        events: &[AssetEvent],
        buffers: &mut BufferStore,
    ) -> usize {
        let mut removed = 0;
        for event in events {
            let id = match event {
                AssetEvent::Reloaded { id }
                | AssetEvent::Unloaded { id }
                | AssetEvent::Removed { id } => *id,
                AssetEvent::Loaded { .. }
                | AssetEvent::Failed { .. }
                | AssetEvent::ReloadFailed { .. } => continue,
            };
            if self.remove(id, buffers) {
                removed += 1;
            }
        }
        removed
    }

    /// Invalidate cached meshes without releasing buffer handles.
    ///
    /// This is only used when the render plugin is active without a GPU
    /// `BufferStore`; in normal GPU-backed runs, use `invalidate_asset_events`
    /// so buffers are released through the store.
    pub fn invalidate_asset_events_without_buffers(&mut self, events: &[AssetEvent]) -> usize {
        let mut removed = 0;
        for event in events {
            let id = match event {
                AssetEvent::Reloaded { id }
                | AssetEvent::Unloaded { id }
                | AssetEvent::Removed { id } => *id,
                AssetEvent::Loaded { .. }
                | AssetEvent::Failed { .. }
                | AssetEvent::ReloadFailed { .. } => continue,
            };
            if self.meshes.remove(&id).is_some() {
                removed += 1;
            }
        }
        removed
    }

    pub fn cleanup_stale_ids(
        &mut self,
        live_ids: &std::collections::HashSet<AssetId>,
        buffers: &mut BufferStore,
    ) -> usize {
        self.stale_ids_scratch.clear();
        self.stale_ids_scratch.extend(
            self.meshes
                .keys()
                .copied()
                .filter(|id| !live_ids.contains(id)),
        );
        let count = self.stale_ids_scratch.len();
        while let Some(id) = self.stale_ids_scratch.pop() {
            self.remove(id, buffers);
        }
        count
    }

    pub fn len(&self) -> usize {
        self.meshes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.meshes.is_empty()
    }
}

impl Default for MeshGpuStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Optional per-entity vertex buffer overrides for dynamic mesh output.
///
/// Systems such as cloth simulation can publish a replacement vertex stream
/// here while keeping the base mesh's index buffer and vertex layout.
pub struct MeshVertexOverrideStore {
    overrides: HashMap<Entity, BufferHandle>,
}

impl Resource for MeshVertexOverrideStore {}

impl MeshVertexOverrideStore {
    pub fn new() -> Self {
        Self {
            overrides: HashMap::new(),
        }
    }

    pub fn insert(&mut self, entity: Entity, buffer: BufferHandle) {
        self.overrides.insert(entity, buffer);
    }

    pub fn remove(&mut self, entity: Entity) -> Option<BufferHandle> {
        self.overrides.remove(&entity)
    }

    pub fn get(&self, entity: Entity) -> Option<BufferHandle> {
        self.overrides.get(&entity).copied()
    }

    pub fn len(&self) -> usize {
        self.overrides.len()
    }

    pub fn is_empty(&self) -> bool {
        self.overrides.is_empty()
    }
}

impl Default for MeshVertexOverrideStore {
    fn default() -> Self {
        Self::new()
    }
}

/// ECS system helper that invalidates cached GPU meshes for asset lifecycle events.
pub fn invalidate_mesh_gpu_cache_system(
    events: EventReader<'_, AssetEvent>,
    mut meshes: ResMut<'_, MeshGpuStore>,
    buffers: Option<ResMut<'_, BufferStore>>,
) {
    if let Some(mut buffers) = buffers {
        meshes.invalidate_asset_events(events.read(), &mut buffers);
    } else {
        meshes.invalidate_asset_events_without_buffers(events.read());
    }
}

#[cfg(test)]
#[path = "tests/gpu_mesh/mod.rs"]
mod tests;
