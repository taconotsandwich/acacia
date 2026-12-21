//! Engine-internal helpers for `acacia-zone`.

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::World;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_node::NodeComponentRegistry;

use crate::{ZoneError, ZoneLayerMask, ZoneOverride, ZoneOverrideRegistry, ZoneProfile, ZoneQuery};
#[cfg(feature = "dimension-2d")]
use crate::{ZoneQuery2D, ZoneSnapshot2D};
#[cfg(feature = "dimension-3d")]
use crate::{ZoneQuery3D, ZoneSnapshot3D};

/// Decode a `ZoneProfile` document against `registry`.
pub fn decode_zone_profile(bytes: &[u8], registry: &ZoneOverrideRegistry) -> Result<ZoneProfile, ZoneError> {
    ZoneProfile::decode_bytes(bytes, registry)
}

#[cfg(feature = "dimension-2d")]
pub fn register_zone_2d_descriptor(registry: &mut NodeComponentRegistry) {
    crate::zone2d::register(registry);
}

#[cfg(feature = "dimension-3d")]
pub fn register_zone_3d_descriptor(registry: &mut NodeComponentRegistry) {
    crate::zone3d::register(registry);
}

/// Acquires the latest committed 2D zone snapshot without scanning ECS.
#[cfg(feature = "dimension-2d")]
pub fn snapshot_2d(world: &World) -> ZoneSnapshot2D {
    crate::snapshot::snapshot_2d(world)
}

/// Acquires the latest committed 3D zone snapshot without scanning ECS.
#[cfg(feature = "dimension-3d")]
pub fn snapshot_3d(world: &World) -> ZoneSnapshot3D {
    crate::snapshot::snapshot_3d(world)
}

#[cfg(feature = "dimension-2d")]
pub fn zone_query_into_2d(query: ZoneQuery) -> Option<ZoneQuery2D<'static>> {
    query.unwrap_2d()
}

#[cfg(feature = "dimension-3d")]
pub fn zone_query_into_3d(query: ZoneQuery) -> Option<ZoneQuery3D<'static>> {
    query.unwrap_3d()
}

pub fn zone_query_layers(query: &ZoneQuery) -> ZoneLayerMask {
    query.query_layers()
}

pub fn zone_query_snapshot_revision(query: &ZoneQuery) -> u64 {
    query.query_snapshot_revision()
}

pub fn zone_query_resolve_override<T: ZoneOverride>(query: &ZoneQuery, base: T) -> Result<T, ZoneError> {
    query.resolve_typed_override(base)
}
