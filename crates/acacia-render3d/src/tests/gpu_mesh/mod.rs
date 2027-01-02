use acacia_core::Vector3;
use acacia_core::engine::EntityBits;
use std::sync::Arc;

use acacia_loader::AssetError;

use super::*;

fn cached_mesh() -> GpuMesh {
    GpuMesh {
        vertex_buffer: GpuBufferId::PLACEHOLDER,
        index_buffer: GpuBufferId::PLACEHOLDER,
        vertex_count: 3,
        index_count: 3,
        vertex_format: MeshVertexAttributes::Position,
        has_lightmap_uvs: false,
    }
}

#[test]
fn mesh_vertex_override_store_tracks_entity_buffers() {
    let entity = Entity::new(7, 1);
    let mut store = MeshVertexOverrideStore::new();

    assert!(store.is_empty());
    store.insert(entity, GpuBufferId::PLACEHOLDER);

    assert_eq!(store.get(entity), Some(GpuBufferId::PLACEHOLDER));
    assert_eq!(store.len(), 1);
    assert_eq!(store.remove(entity), Some(GpuBufferId::PLACEHOLDER));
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

    assert_eq!(store.len(), 2);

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
    app.add_system(acacia_ecs::Phase::PreRender, invalidate_mesh_gpu_cache_system);

    app.world.send_event(AssetEvent::Removed { id });
    app.update();

    assert!(app.world.resource::<MeshGpuStore>().is_empty());
}

#[test]
fn runtime_mesh_cleanup_stale_and_remove_without_gpu() {
    let mut registry = crate::RuntimeMeshRegistry::new();
    let live = registry
        .create(&crate::MeshData {
            positions: &[
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, 1.0, 0.0),
            ],
            indices: &[0, 1, 2],
            ..Default::default()
        })
        .unwrap();
    let stale = registry
        .create(&crate::MeshData {
            positions: &[
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(0.0, 1.0, 0.0),
            ],
            indices: &[0, 1, 2],
            ..Default::default()
        })
        .unwrap();

    let mut store = MeshGpuStore::new();
    store.runtime_meshes.insert(live, (1, cached_mesh()));
    store.runtime_meshes.insert(stale, (1, cached_mesh()));
    let mut buffers = BufferStore::new();

    assert!(store.get_runtime(live, 1).is_some());
    assert!(store.get_runtime(live, 2).is_none());
    assert_eq!(store.len(), 2);

    let live_set = std::collections::HashSet::from([live]);
    assert_eq!(store.cleanup_stale_runtime(&live_set, &mut buffers), 1);
    assert!(store.get_runtime(live, 1).is_some());
    assert!(store.get_runtime(stale, 1).is_none());

    assert!(store.remove_runtime(live, &mut buffers));
    assert!(!store.remove_runtime(live, &mut buffers));
    assert!(store.is_empty());
}

mod lightmap_uv;
