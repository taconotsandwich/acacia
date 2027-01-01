use acacia_core::{AssetRef, Entity};

use crate::ZoneProfile;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::resolve::RawZoneHit;

/// One zone that covers a query's point, whatever override types its
/// profile holds: the zone's entity, its profile, its priority, whether it
/// is global, and the factor it applies with there, its weight times its
/// falloff.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ZoneHit {
    pub entity: Entity,
    pub profile: AssetRef<ZoneProfile>,
    pub priority: i32,
    pub is_global: bool,
    pub factor: f32,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl ZoneHit {
    pub(crate) fn from_raw(hit: &RawZoneHit) -> Self {
        Self {
            entity: hit.entity,
            profile: AssetRef::new(hit.profile_id),
            priority: hit.priority,
            is_global: hit.is_global,
            factor: hit.factor,
        }
    }
}
