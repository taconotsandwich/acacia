use alloc::borrow::ToOwned;

use acacia_app::App;
use acacia_core::AssetId;
use acacia_inspection::{InspectionRegistry, InspectionRequest, PlaySessionId};

use super::*;
use crate::{AssetLoaderPlugin, Bytes};

#[test]
fn registered_loader_provider_snapshots_handle_states_and_cache_stats() {
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(AssetLoaderPlugin);
    let registry = InspectionRegistry::from_world(&app.world);
    assert!(registry.domains().contains(&LOADER_INSPECTION_DOMAIN));
    app.world.resource_mut::<AssetMemoryConfig>().budget_mb = 64;

    let loaded_id = AssetId::from_uuid(Uuid::from_u128(1));
    let failed_id = AssetId::from_uuid(Uuid::from_u128(2));
    let unref_id = AssetId::from_uuid(Uuid::from_u128(3));
    let server = app.world.resource::<AssetServer>();
    let _keep = server.load_from_bytes::<Bytes>(loaded_id, b"hello");
    let _extra = server.load_from_bytes::<Bytes>(failed_id, b"x");
    let dropped = server.load_from_bytes::<Bytes>(unref_id, b"cached-data");
    let unref_untyped = server.get_untyped_handle(unref_id).unwrap();
    drop(dropped);
    assert_eq!(unref_untyped.ref_count(), 0);
    drop(unref_untyped);
    // Trigger failed state via load::<Bytes> with no provider.
    let missing_id = AssetId::from_uuid(Uuid::from_u128(4));
    let failed = server.load::<Bytes>(missing_id);
    assert_eq!(failed.state(), acacia_core::AssetState::Failed);
    server.enforce_memory_budget(&AssetMemoryConfig {
        budget_mb: 64,
        unreferenced_pool_mb: 256,
    });

    let session = PlaySessionId::fresh();
    let reply = registry
        .answer_capture(
            Some(session),
            5,
            InspectionRequest {
                session,
                domain: LOADER_INSPECTION_DOMAIN.to_owned(),
                query: Vec::new(),
            },
            &app.world,
        )
        .expect("capture succeeds");
    assert_eq!(reply.records.len(), 1);
    let snapshot = decode_loader_inspection(&reply.records[0].payload).unwrap();
    assert_eq!(snapshot.total_handles, 4);
    assert_eq!(snapshot.loaded, 3);
    assert_eq!(snapshot.failed, 1);
    assert_eq!(snapshot.loading, 0);
    assert_eq!(snapshot.cached_unreferenced, 1);
    assert!(snapshot.resident_total_bytes > 0);
    assert_eq!(snapshot.budget_mb, 64);
}
