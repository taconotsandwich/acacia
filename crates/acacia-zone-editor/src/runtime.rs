//! Live runtime `InspectionProvider` for `acacia.zone` snapshots and queries.

use acacia_ecs::World;
use acacia_inspection::{InspectionProvider, InspectionProviderFactory, InspectionRecord, identity};

use crate::debugger::report::{
    ZONE_INSPECTION_DOMAIN, ZoneDebugQueryRequest, ZoneDebugSourceKind, build_zone_debug_report,
};

/// Play-session inspection provider evaluating live `Zones` snapshots and `ZoneOverrideRegistry` schemas.
pub struct ZoneInspectionProvider;

impl InspectionProvider for ZoneInspectionProvider {
    fn domain(&self) -> &str {
        ZONE_INSPECTION_DOMAIN
    }

    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let request = ZoneDebugQueryRequest::from_bytes(query)?;
        let report = build_zone_debug_report(world, &request, ZoneDebugSourceKind::RuntimePlay);
        let payload = serde_json::to_vec(&report).map_err(|err| err.to_string())?;
        Ok(vec![InspectionRecord {
            identity: identity(acacia_core::AssetId::NIL.uuid(), None),
            payload,
        }])
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[linkme::distributed_slice(acacia_inspection::LINKED_INSPECTION_PROVIDERS)]
#[linkme(crate = linkme)]
static LINKED_ZONE_INSPECTION_PROVIDER: InspectionProviderFactory =
    InspectionProviderFactory(|| Box::new(ZoneInspectionProvider));

pub(crate) fn register_runtime() {
    acacia_inspection::register_linked_provider(InspectionProviderFactory(|| Box::new(ZoneInspectionProvider)));
}
