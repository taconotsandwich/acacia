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
            acacia_gpu::BufferUsages::VERTEX | acacia_gpu::BufferUsages::COPY_SRC,
        );

        let index_buffer = buffers.create_init(
            gpu,
            "mesh_index",
            index_data,
            acacia_gpu::BufferUsages::INDEX | acacia_gpu::BufferUsages::COPY_SRC,
        );

        let gpu_mesh = GpuMesh {
            vertex_buffer,
            index_buffer,
            vertex_count: mesh.vertex_count() as u32,
            index_count: mesh.index_count() as u32,
            vertex_format: mesh.vertex_format,
        };

        self.meshes.insert(id, gpu_mesh);
        self.meshes.get(&id)
    }

    /// Remove a mesh from the GPU cache and destroy its buffers.
    pub fn remove(&mut self, id: AssetId, buffers: &mut BufferStore) -> bool {
        if let Some(gpu_mesh) = self.meshes.remove(&id) {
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
mod tests {
    use std::sync::Arc;

    use acacia_loader::AssetError;

    use super::*;

    fn cached_mesh() -> GpuMesh {
        GpuMesh {
            vertex_buffer: BufferHandle::PLACEHOLDER,
            index_buffer: BufferHandle::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: VertexFormat::Position,
        }
    }

    #[test]
    fn mesh_vertex_override_store_tracks_entity_buffers() {
        let entity = Entity::new(7, 1);
        let mut store = MeshVertexOverrideStore::new();

        assert!(store.is_empty());
        store.insert(entity, BufferHandle::PLACEHOLDER);

        assert_eq!(store.get(entity), Some(BufferHandle::PLACEHOLDER));
        assert_eq!(store.len(), 1);
        assert_eq!(store.remove(entity), Some(BufferHandle::PLACEHOLDER));
        assert!(store.get(entity).is_none());
    }

    #[test]
    fn invalidate_asset_events_removes_reload_unload_and_remove() {
        let reload = AssetId::new();
        let unload = AssetId::new();
        let remove = AssetId::new();
        let keep = AssetId::new();
        let mut store = MeshGpuStore::new();
        store.meshes.insert(reload, cached_mesh());
        store.meshes.insert(unload, cached_mesh());
        store.meshes.insert(remove, cached_mesh());
        store.meshes.insert(keep, cached_mesh());
        let mut buffers = BufferStore::new();

        let removed = store.invalidate_asset_events(
            &[
                AssetEvent::Reloaded { id: reload },
                AssetEvent::Unloaded { id: unload },
                AssetEvent::Removed { id: remove },
                AssetEvent::Loaded {
                    id: keep,
                    type_id: acacia_core::AssetTypeId::of::<Mesh>(),
                },
            ],
            &mut buffers,
        );

        assert_eq!(removed, 3);
        assert_eq!(store.len(), 1);
        assert!(store.get(keep).is_some());
    }

    #[test]
    fn invalidate_asset_events_ignores_failed_events() {
        let id = AssetId::new();
        let mut store = MeshGpuStore::new();
        store.meshes.insert(id, cached_mesh());
        let mut buffers = BufferStore::new();

        let removed = store.invalidate_asset_events(
            &[
                AssetEvent::Failed {
                    id,
                    error: Arc::new(AssetError::NotFound("missing".into())),
                },
                AssetEvent::ReloadFailed {
                    id,
                    error: Arc::new(AssetError::Provider("reload failed".into())),
                },
            ],
            &mut buffers,
        );

        assert_eq!(removed, 0);
        assert!(store.get(id).is_some());
    }

    #[test]
    fn cleanup_stale_ids_keeps_only_live_meshes() {
        let live = AssetId::new();
        let stale = AssetId::new();
        let mut store = MeshGpuStore::new();
        store.meshes.insert(live, cached_mesh());
        store.meshes.insert(stale, cached_mesh());
        let mut buffers = BufferStore::new();
        let live_ids = std::collections::HashSet::from([live]);

        let removed = store.cleanup_stale_ids(&live_ids, &mut buffers);

        assert_eq!(removed, 1);
        assert!(store.get(live).is_some());
        assert!(store.get(stale).is_none());
    }

    #[test]
    fn cleanup_stale_ids_reuses_stale_scratch() {
        let live = AssetId::new();
        let mut store = MeshGpuStore::new();
        store.meshes.insert(live, cached_mesh());
        for _ in 0..32 {
            store.meshes.insert(AssetId::new(), cached_mesh());
        }
        let mut buffers = BufferStore::new();
        let live_ids = std::collections::HashSet::from([live]);

        let removed = store.cleanup_stale_ids(&live_ids, &mut buffers);
        let capacity = store.stale_ids_scratch.capacity();

        assert_eq!(removed, 32);
        assert!(capacity >= 32);
        assert!(store.stale_ids_scratch.is_empty());
        assert_eq!(store.len(), 1);

        let removed = store.cleanup_stale_ids(&live_ids, &mut buffers);

        assert_eq!(removed, 0);
        assert_eq!(store.stale_ids_scratch.capacity(), capacity);
        assert!(store.stale_ids_scratch.is_empty());
    }

    #[test]
    fn invalidate_mesh_gpu_cache_system_reads_asset_events() {
        let id = AssetId::new();
        let mut app = acacia_app::App::new();
        app.add_event::<AssetEvent>();
        app.add_resource(BufferStore::new());
        app.add_resource(MeshGpuStore::new());
        app.world
            .resource_mut::<MeshGpuStore>()
            .meshes
            .insert(id, cached_mesh());
        app.add_system(
            acacia_ecs::Phase::PreRender,
            invalidate_mesh_gpu_cache_system,
        );

        app.world.send_event(AssetEvent::Removed { id });
        app.update();

        assert!(app.world.resource::<MeshGpuStore>().is_empty());
    }
}
