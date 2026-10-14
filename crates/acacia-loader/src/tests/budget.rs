use crate::{AssetMemoryConfig, AssetServer, Bytes, BytesLoader, PriorityTier};
use acacia_core::AssetId;

#[test]
fn referenced_only_pressure_is_reported_without_any_eviction() {
    let mut server = AssetServer::new();
    server.register_loader(BytesLoader);
    let id = AssetId::new();
    let handle = server.load_from_bytes::<Bytes>(id, &vec![0; 2 * 1024 * 1024]);
    let config = AssetMemoryConfig {
        budget_mb: 1,
        unreferenced_pool_mb: 256,
    };
    let pressure = server.enforce_memory_budget(&config).unwrap();
    assert_eq!(
        pressure.current_usage_bytes,
        2 * 1024 * 1024 + core::mem::size_of::<Bytes>() as u64
    );
    assert_eq!(
        pressure.overshoot_bytes,
        pressure.current_usage_bytes - 1024 * 1024
    );
    assert!(handle.get().is_some());
    assert!(server.get_handle::<Bytes>(id).is_some());
    let reader = handle.get().unwrap();
    drop(handle);
    assert_eq!(server.enforce_memory_budget(&config), Some(pressure));
    drop(reader);
    assert!(server.enforce_memory_budget(&config).is_none());
    assert!(server.get_handle::<Bytes>(id).is_none());
    assert_eq!(server.resident_memory().total_bytes(), 0);
}

#[test]
fn total_budget_reclaims_cache_even_below_its_independent_limit() {
    let mut server = AssetServer::new();
    server.register_loader(BytesLoader);
    let live = server.load_from_bytes::<Bytes>(AssetId::new(), &vec![0; 600_000]);
    let cached_id = AssetId::new();
    drop(server.load_from_bytes::<Bytes>(cached_id, &vec![0; 800_000]));
    let config = AssetMemoryConfig {
        budget_mb: 1,
        unreferenced_pool_mb: 256,
    };
    assert!(server.enforce_memory_budget(&config).is_none());
    assert!(server.get_handle::<Bytes>(cached_id).is_none());
    assert!(live.get().is_some());
    assert!(server.resident_memory().total_bytes() < 1024 * 1024);
}

#[test]
fn stale_priorities_and_references_cannot_evict_live_allocations() {
    let mut server = AssetServer::new();
    server.register_loader(BytesLoader);
    let pinned = AssetId::new();
    let active = AssetId::new();
    let free = AssetId::new();
    for id in [pinned, active, free] {
        drop(server.load_from_bytes::<Bytes>(id, &[0; 100]));
    }
    server.update_eviction_pool();
    server.set_priority(pinned, PriorityTier::Critical);
    let active_handle = server.get_handle::<Bytes>(active).unwrap();
    assert_eq!(server.run_eviction(0), vec![free]);
    assert!(server.get_handle::<Bytes>(pinned).is_some());
    assert!(active_handle.get().is_some());
    assert_eq!(server.eviction_pool_bytes(), 0);
}

#[test]
fn pinned_pressure_and_retained_revisions_remain_accounted() {
    let mut server = AssetServer::new();
    server.register_loader(BytesLoader);
    let id = AssetId::new();
    let handle = server.load_from_bytes::<Bytes>(id, &vec![0; 2 * 1024 * 1024]);
    let old = handle.get().unwrap();
    server.perform_reload(id, &[1; 16]).unwrap();
    drop(handle);
    server.set_priority(id, PriorityTier::Critical);
    let config = AssetMemoryConfig {
        budget_mb: 1,
        unreferenced_pool_mb: 0,
    };
    assert!(server.enforce_memory_budget(&config).is_some());
    assert!(server.get_handle::<Bytes>(id).is_some());
    drop(old);
    assert!(server.enforce_memory_budget(&config).is_none());
    assert_eq!(server.resident_memory().pinned.allocations, 1);
}

#[test]
fn cache_refresh_uses_new_revision_size_and_release_removes_pool_entries() {
    let mut server = AssetServer::new();
    server.register_loader(BytesLoader);
    let id = AssetId::new();
    drop(server.load_from_bytes::<Bytes>(id, &[0; 8]));
    server.update_eviction_pool();
    server.perform_reload(id, &[0; 256]).unwrap();
    server.update_eviction_pool();
    assert_eq!(
        server.eviction_pool_bytes(),
        256 + core::mem::size_of::<Bytes>() as u64
    );
    server.release(id);
    assert_eq!(server.eviction_pool_bytes(), 0);
    assert_eq!(server.resident_memory().total_bytes(), 0);
}
