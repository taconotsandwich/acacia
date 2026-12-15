//! Live runtime `InspectionProvider` for `acacia.zone` snapshots and queries.

use acacia_ecs::World;
use acacia_inspection::{InspectionProvider, InspectionProviderError, InspectionRecord, identity};

use crate::debugger::report::{
    ZONE_INSPECTION_DOMAIN, ZoneDebugQueryRequest, ZoneDebugSourceKind, build_zone_debug_report,
};

/// Play-session inspection provider evaluating live `Zones` snapshots and `ZoneOverrideRegistry` schemas.
pub struct ZoneInspectionProvider;

impl InspectionProvider for ZoneInspectionProvider {
    fn domain(&self) -> &str {
        ZONE_INSPECTION_DOMAIN
    }

    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        let request = ZoneDebugQueryRequest::from_bytes(query)
            .map_err(|err| InspectionProviderError::InvalidQuery(err.into()))?;
        let report = build_zone_debug_report(world, &request, ZoneDebugSourceKind::RuntimePlay);
        let payload = serde_json::to_vec(&report).map_err(|err| InspectionProviderError::Domain(Box::new(err)))?;
        Ok(vec![InspectionRecord {
            identity: identity(acacia_core::AssetId::NIL.value(), None),
            payload,
        }])
    }
}
