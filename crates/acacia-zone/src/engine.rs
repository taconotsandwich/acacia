//! Engine-internal helpers and world entry points for `acacia-zone`.

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::{AssetServer, Handle};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_node::NodeComponentRegistry;

use crate::{ZoneError, ZoneLayerMask, ZoneOverride, ZoneOverrideRegistry, ZoneProfile, ZoneQuery, ZoneType};
#[cfg(feature = "dimension-2d")]
use crate::{ZoneQuery2D, ZoneSnapshot2D};
#[cfg(feature = "dimension-3d")]
use crate::{ZoneQuery3D, ZoneSnapshot3D};

/// World-level zone installation, snapshot preparation, and point queries.
pub struct Zones;

impl Zones {
    pub fn install(world: &mut World) {
        if world.get_resource::<ZoneOverrideRegistry>().is_none() {
            world.insert_resource(ZoneOverrideRegistry::default());
        }
        #[cfg(feature = "dimension-2d")]
        crate::zone2d::install(world);
        #[cfg(feature = "dimension-3d")]
        crate::zone3d::install(world);
        crate::snapshot::ZonesState::install(world);
        let registry = world.resource::<ZoneOverrideRegistry>().clone();
        if let Some(server) = world.get_resource_mut::<AssetServer>() {
            server.register_loader(crate::loader::ZoneProfileLoader::new(registry));
        }
    }
}

/// Look up the index (`0..32`) of a zone layer by name, or `-1` if absent.
pub fn zone_layer_name_to_layer(world: &World, name: &str) -> Result<i32, ZoneError> {
    ZoneLayerMask::name_to_layer(world, name)
}

/// Return the configured name for zone layer `layer` (`0..32`), or `None` if unnamed.
pub fn zone_layer_to_name(world: &World, layer: i32) -> Result<Option<String>, ZoneError> {
    ZoneLayerMask::layer_to_name(world, layer)
}

/// Resolve a list of zone layer names into a combined bitmask.
pub fn zone_layer_names_to_mask<I>(world: &World, names: I) -> Result<ZoneLayerMask, ZoneError>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    ZoneLayerMask::names_to_mask(world, names)
}

/// Load a [`ZoneProfile`] asset through `world`'s [`AssetServer`].
pub fn load_zone_profile(world: &World, asset_id: AssetId) -> Handle<ZoneProfile> {
    ZoneProfile::load(world, asset_id)
}

/// Publish an in-memory [`ZoneProfile`] into `world`'s [`AssetServer`].
pub fn publish_zone_profile(
    profile: &ZoneProfile,
    world: &World,
    asset_id: AssetId,
) -> Result<Handle<ZoneProfile>, ZoneError> {
    profile.publish(world, asset_id)
}

/// Decode a `ZoneProfile` document against `registry`.
pub fn decode_zone_profile(bytes: &[u8], registry: &ZoneOverrideRegistry) -> Result<ZoneProfile, ZoneError> {
    ZoneProfile::decode_bytes(bytes, registry)
}

/// Encode `profile` as the document [`decode_zone_profile`] and the profile
/// loader read.
#[cfg(any(feature = "authoring", test))]
pub fn encode_zone_profile(profile: &ZoneProfile) -> Result<Vec<u8>, ZoneError> {
    profile.encode_bytes()
}

/// Set the override `binding` names in `profile` to `value`, replacing any
/// value the profile held for that type. Scripts only read profiles; the
/// editor and the engine build them through these functions.
pub fn insert_zone_override<T>(profile: &mut ZoneProfile, binding: &ZoneType<T>, value: T) -> Result<(), ZoneError> {
    profile.insert(binding, value)
}

/// Remove the override `binding` names from `profile`, returning whether the
/// profile held one.
pub fn remove_zone_override<T>(profile: &mut ZoneProfile, binding: &ZoneType<T>) -> Result<bool, ZoneError> {
    profile.remove(binding)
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
