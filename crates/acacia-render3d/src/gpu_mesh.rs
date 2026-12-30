use std::collections::{HashMap, HashSet};

use acacia_core::AssetState;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{
    Resource,
    system::param::{EventReader, ResMut},
};
use acacia_gpu::{BufferStore, GpuBufferId, GpuDevice};
use acacia_loader::{AssetEvent, Handle};
use acacia_mesh::{Mesh, MeshVertexAttributes};

use crate::runtime_mesh::{RuntimeMeshHandle, RuntimeMeshRegistry};

/// GPU-side mesh data: vertex buffer, index buffer, and counts.
#[derive(Debug, Clone)]
pub struct GpuMesh {
    pub vertex_buffer: GpuBufferId,
    pub index_buffer: GpuBufferId,
    pub vertex_count: u32,
    pub index_count: u32,
    pub vertex_format: MeshVertexAttributes,
    pub has_lightmap_uvs: bool,
}

/// Upload `mesh`'s interleaved `SurfaceVertex` and `u32` index streams to GPU buffers.
fn upload_mesh_buffers(mesh: &Mesh, gpu: &GpuDevice, buffers: &mut BufferStore) -> GpuMesh {
    let vertex_data = acacia_mesh::engine::interleaved_vertex_data(mesh);
    let index_data = bytemuck::cast_slice::<u32, u8>(acacia_mesh::engine::indices(mesh));

    // COPY_SRC lets the GPU-driven batch builder copy this mesh's geometry
    // into MeshPool via `copy_buffer_to_buffer` (no CPU round-trip). It is
    // additive: direct draw paths still bind these buffers as VERTEX/INDEX.
    let vertex_buffer = buffers.create_init(
        gpu,
        "mesh_vertex",
        &vertex_data,
        acacia_rhi::BufferUsages::VERTEX | acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_SRC,
    );

    let index_buffer = buffers.create_init(
        gpu,
        "mesh_index",
        index_data,
        acacia_rhi::BufferUsages::INDEX | acacia_rhi::BufferUsages::COPY_SRC,
    );

    GpuMesh {
        vertex_buffer,
        index_buffer,
        vertex_count: mesh.vertex_count() as u32,
        index_count: mesh.index_count() as u32,
        vertex_format: acacia_mesh::engine::vertex_format(mesh),
        has_lightmap_uvs: acacia_mesh::engine::lightmap_uvs(mesh).is_some_and(|uvs| {
            uvs.iter()
                .flatten()
                .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
        }),
    }
}

/// ECS resource that caches GPU-uploaded meshes. Lazily uploads on first use.
pub struct MeshGpuStore {
    meshes: HashMap<AssetId, GpuMesh>,
    runtime_meshes: HashMap<RuntimeMeshHandle, (u64, GpuMesh)>,
    stale_ids_scratch: Vec<AssetId>,
    stale_runtime_scratch: Vec<RuntimeMeshHandle>,
}

impl Resource for MeshGpuStore {}

impl MeshGpuStore {
    pub fn new() -> Self {
        Self {
            meshes: HashMap::new(),
            runtime_meshes: HashMap::new(),
            stale_ids_scratch: Vec::new(),
            stale_runtime_scratch: Vec::new(),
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
        if handle.state() != AssetState::Loaded {
            return None;
        }

        if self.meshes.contains_key(&id) {
            return self.meshes.get(&id);
        }

        let mesh = handle.get()?;
        let gpu_mesh = upload_mesh_buffers(&mesh, gpu, buffers);
        self.meshes.insert(id, gpu_mesh);
        self.meshes.get(&id)
    }

    /// Get or upload a [`crate::RuntimeMesh`] to the GPU, re-uploading when its
    /// revision changes and returning `None` if `handle` is no longer live.
    pub fn get_or_upload_runtime(
        &mut self,
        handle: RuntimeMeshHandle,
        registry: &RuntimeMeshRegistry,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<&GpuMesh> {
        let entry = registry.get(handle)?;
        let revision = entry.revision();
        let up_to_date = self
            .runtime_meshes
            .get(&handle)
            .is_some_and(|(cached_rev, _)| *cached_rev == revision);
        if up_to_date {
            return self.runtime_meshes.get(&handle).map(|(_, gpu_mesh)| gpu_mesh);
        }
        if let Some((_, old)) = self.runtime_meshes.remove(&handle) {
            let _ = buffers.destroy(old.vertex_buffer);
            let _ = buffers.destroy(old.index_buffer);
        }
        let gpu_mesh = upload_mesh_buffers(entry.mesh(), gpu, buffers);
        self.runtime_meshes.insert(handle, (revision, gpu_mesh));
        self.runtime_meshes.get(&handle).map(|(_, gpu_mesh)| gpu_mesh)
    }

    /// Remove an asset mesh from the GPU cache and destroy its buffers.
    pub fn remove(&mut self, id: AssetId, buffers: &mut BufferStore) -> bool {
        if let Some(gpu_mesh) = self.meshes.remove(&id) {
            let _ = buffers.destroy(gpu_mesh.vertex_buffer);
            let _ = buffers.destroy(gpu_mesh.index_buffer);
            true
        } else {
            false
        }
    }

    /// Remove a runtime mesh from the GPU cache and destroy its buffers.
    pub fn remove_runtime(&mut self, handle: RuntimeMeshHandle, buffers: &mut BufferStore) -> bool {
        if let Some((_, gpu_mesh)) = self.runtime_meshes.remove(&handle) {
            let _ = buffers.destroy(gpu_mesh.vertex_buffer);
            let _ = buffers.destroy(gpu_mesh.index_buffer);
            true
        } else {
            false
        }
    }

    /// Get a cached GPU mesh by asset ID, without uploading.
    pub fn get(&self, id: AssetId) -> Option<&GpuMesh> {
        self.meshes.get(&id)
    }

    /// Get a cached runtime GPU mesh if its revision matches `expected_revision`.
    pub fn get_runtime(&self, handle: RuntimeMeshHandle, expected_revision: u64) -> Option<&GpuMesh> {
        self.runtime_meshes
            .get(&handle)
            .and_then(|(rev, gpu_mesh)| (*rev == expected_revision).then_some(gpu_mesh))
    }

    /// Invalidate cached meshes for asset lifecycle events.
    ///
    /// Reloaded, unloaded, and removed assets must be uploaded again on their
    /// next use so draw calls cannot retain stale GPU buffers.
    pub fn invalidate_asset_events(&mut self, events: &[AssetEvent], buffers: &mut BufferStore) -> usize {
        let mut removed = 0;
        for id in events.iter().filter_map(stale_asset) {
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
        for id in events.iter().filter_map(stale_asset) {
            if self.meshes.remove(&id).is_some() {
                removed += 1;
            }
        }
        removed
    }

    pub fn cleanup_stale_ids(&mut self, live_ids: &HashSet<AssetId>, buffers: &mut BufferStore) -> usize {
        self.stale_ids_scratch.clear();
        self.stale_ids_scratch
            .extend(self.meshes.keys().copied().filter(|id| !live_ids.contains(id)));
        let count = self.stale_ids_scratch.len();
        while let Some(id) = self.stale_ids_scratch.pop() {
            self.remove(id, buffers);
        }
        count
    }

    /// Evict cached runtime GPU meshes whose handles are not in `live_handles`.
    pub fn cleanup_stale_runtime(
        &mut self,
        live_handles: &HashSet<RuntimeMeshHandle>,
        buffers: &mut BufferStore,
    ) -> usize {
        self.stale_runtime_scratch.clear();
        self.stale_runtime_scratch.extend(
            self.runtime_meshes
                .keys()
                .copied()
                .filter(|handle| !live_handles.contains(handle)),
        );
        let count = self.stale_runtime_scratch.len();
        while let Some(handle) = self.stale_runtime_scratch.pop() {
            self.remove_runtime(handle, buffers);
        }
        count
    }

    pub fn len(&self) -> usize {
        self.meshes.len() + self.runtime_meshes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.meshes.is_empty() && self.runtime_meshes.is_empty()
    }
}

impl Default for MeshGpuStore {
    fn default() -> Self {
        Self::new()
    }
}

/// The asset `event` reloaded, unloaded or removed: whatever was built from
/// its earlier payload is stale.
pub(crate) fn stale_asset(event: &AssetEvent) -> Option<AssetId> {
    match event {
        AssetEvent::Reloaded { id } | AssetEvent::Unloaded { id } | AssetEvent::Removed { id } => Some(*id),
        AssetEvent::Loaded { .. } | AssetEvent::Failed { .. } | AssetEvent::ReloadFailed { .. } => None,
    }
}

/// Optional per-entity vertex buffer overrides for dynamic mesh output.
///
/// Systems such as cloth simulation can publish a replacement vertex stream
/// here while keeping the base mesh's index buffer and vertex layout.
pub struct MeshVertexOverrideStore {
    overrides: HashMap<Entity, GpuBufferId>,
}

impl Resource for MeshVertexOverrideStore {}

impl MeshVertexOverrideStore {
    pub fn new() -> Self {
        Self {
            overrides: HashMap::new(),
        }
    }

    pub fn insert(&mut self, entity: Entity, buffer: GpuBufferId) {
        self.overrides.insert(entity, buffer);
    }

    pub fn remove(&mut self, entity: Entity) -> Option<GpuBufferId> {
        self.overrides.remove(&entity)
    }

    pub fn get(&self, entity: Entity) -> Option<GpuBufferId> {
        self.overrides.get(&entity).copied()
    }

    /// The entities that hold an override, in no order.
    pub(crate) fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.overrides.keys().copied()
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
