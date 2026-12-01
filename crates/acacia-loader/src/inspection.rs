//! Runtime inspection provider for [`AssetServer`] (`"acacia.loader"` domain).

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use acacia_binary::typed_payload;
use acacia_ecs::World;
use acacia_inspection::{InspectionProvider, InspectionRecord, identity};
#[cfg(not(target_arch = "wasm32"))]
use acacia_inspection::{InspectionProviderFactory, LINKED_INSPECTION_PROVIDERS};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{AssetMemoryConfig, AssetServer};

/// Inspection domain registered for asset loading and memory residency.
pub const LOADER_INSPECTION_DOMAIN: &str = "acacia.loader";

/// Typed-payload schema tag for [`LoaderInspection`].
pub const LOADER_INSPECTION_PAYLOAD: &str = "acacia.loader.inspection.summary";

/// Summary of loaded, loading, failed, cached, and resident asset counts and bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoaderInspection {
    pub total_handles: u64,
    pub not_loaded: u64,
    pub loading: u64,
    pub loaded: u64,
    pub failed: u64,
    pub missing: u64,
    pub cached_unreferenced: u64,
    pub eviction_pool_bytes: u64,
    pub resident_total_bytes: u64,
    pub referenced_bytes: u64,
    pub referenced_allocations: u64,
    pub unreferenced_bytes: u64,
    pub unreferenced_allocations: u64,
    pub pinned_bytes: u64,
    pub pinned_allocations: u64,
    pub retained_revisions_bytes: u64,
    pub retained_revisions_allocations: u64,
    pub unknown_allocations: u64,
    pub budget_mb: u32,
    pub unreferenced_pool_mb: u32,
}

/// Decode a [`LoaderInspection`] record payload emitted on `"acacia.loader"`.
pub fn decode_loader_inspection(payload: &[u8]) -> Result<LoaderInspection, String> {
    typed_payload::decode(LOADER_INSPECTION_PAYLOAD, payload).map_err(|err| err.to_string())
}

/// [`InspectionProvider`] serving the `"acacia.loader"` domain.
pub struct LoaderInspectionProvider;

/// Constructs a boxed [`LoaderInspectionProvider`].
pub fn loader_inspection_provider() -> Box<dyn InspectionProvider> {
    Box::new(LoaderInspectionProvider)
}

#[cfg(not(target_arch = "wasm32"))]
#[acacia_inspection::linkme::distributed_slice(LINKED_INSPECTION_PROVIDERS)]
#[linkme(crate = acacia_inspection::linkme)]
static LINKED_LOADER_INSPECTION: InspectionProviderFactory = InspectionProviderFactory(loader_inspection_provider);

impl InspectionProvider for LoaderInspectionProvider {
    fn domain(&self) -> &str {
        LOADER_INSPECTION_DOMAIN
    }

    fn capture(&self, world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let Some(server) = world.get_resource::<AssetServer>() else {
            return Ok(Vec::new());
        };
        let config = world.get_resource::<AssetMemoryConfig>();
        let snapshot = server.inspection_snapshot(config.as_deref());
        let payload = typed_payload::encode(LOADER_INSPECTION_PAYLOAD, &snapshot).map_err(|err| err.to_string())?;
        Ok(vec![InspectionRecord {
            identity: identity(Uuid::nil(), None),
            payload,
        }])
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned;

    use acacia_app::App;
    use acacia_core::AssetId;
    use acacia_inspection::{InspectionRegistry, InspectionRequest, PlaySessionId};

    use super::*;
    use crate::{AssetLoaderPlugin, Bytes};

    #[test]
    fn linked_loader_provider_snapshots_handle_states_and_cache_stats() {
        let registry = InspectionRegistry::from_linked();
        assert!(registry.domains().contains(&LOADER_INSPECTION_DOMAIN));

        let mut app = App::new();
        app.add_plugins(acacia_app::MinimalPlugins);
        app.add_plugin(AssetLoaderPlugin);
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
}
