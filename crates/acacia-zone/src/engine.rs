//! Engine-internal helpers and world entry points for `acacia-zone`.

use acacia_core::{AssetId, SettingBlock, SettingSchema};
use acacia_ecs::World;
use acacia_loader::{AssetServer, Handle};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_node::NodeComponentRegistry;
use acacia_scripting_core::zone_schema_records::ZoneSchemaDeclaration;
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(feature = "dimension-3d")]
use glam::Vec3;

use crate::snapshot::Zones;
use crate::{
    ZoneError, ZoneErrorCode, ZoneLayerMask, ZoneOverride, ZoneOverrideRegistry, ZoneProfile, ZoneQuery,
    ZoneRegistration, ZoneResolveMode, ZoneType,
};
#[cfg(feature = "dimension-2d")]
use crate::{ZoneQuery2D, ZoneSnapshot2D};
#[cfg(feature = "dimension-3d")]
use crate::{ZoneQuery3D, ZoneSnapshot3D};

/// A [`ZoneError`] with `code` that names no zone, profile, type or field.
pub fn zone_error(code: ZoneErrorCode, message: impl Into<String>) -> ZoneError {
    ZoneError::new(code, message)
}

/// The loaded asset a zone holds, for the engine code that loads and reads
/// it. Scripts name assets by reference.
pub trait ZoneProfileHandle: Sized {
    fn profile_handle(&self) -> &Handle<ZoneProfile>;

    fn set_profile_handle(&mut self, profile: Handle<ZoneProfile>);

    #[must_use]
    fn with_profile_handle(mut self, profile: Handle<ZoneProfile>) -> Self {
        self.set_profile_handle(profile);
        self
    }
}

#[cfg(feature = "dimension-2d")]
impl ZoneProfileHandle for crate::Zone2D {
    fn profile_handle(&self) -> &Handle<ZoneProfile> {
        &self.profile
    }

    fn set_profile_handle(&mut self, profile: Handle<ZoneProfile>) {
        self.profile = profile;
    }
}

#[cfg(feature = "dimension-3d")]
impl ZoneProfileHandle for crate::Zone3D {
    fn profile_handle(&self) -> &Handle<ZoneProfile> {
        &self.profile
    }

    fn set_profile_handle(&mut self, profile: Handle<ZoneProfile>) {
        self.profile = profile;
    }
}

/// Install zones into `world`: the override registry, the zone components,
/// the [`Zones`] resource and, with an `AssetServer`, the profile loader.
pub fn install_zones(world: &mut World) {
    if world.get_resource::<ZoneOverrideRegistry>().is_none() {
        world.insert_resource(ZoneOverrideRegistry::default());
    }
    #[cfg(feature = "dimension-2d")]
    crate::zone2d::install(world);
    #[cfg(feature = "dimension-3d")]
    crate::zone3d::install(world);
    Zones::install(world);
    let registry = world.resource::<ZoneOverrideRegistry>().clone();
    if let Some(mut server) = world.get_resource_mut::<AssetServer>() {
        server.register_loader(crate::loader::ZoneProfileLoader::new(registry));
    }
}

/// Synchronize the committed zone snapshots with pending ECS mutations,
/// transform propagation, profile reloads, schema updates and the zone layer
/// names.
pub fn prepare_zones(world: &mut World) {
    Zones::prepare(world);
}

/// The zones covering `point` in `world`'s committed 2D snapshot; none when
/// zones are not installed.
#[cfg(feature = "dimension-2d")]
pub fn query_zones_2d(world: &World, point: Vec2, layers: ZoneLayerMask) -> Result<ZoneQuery2D<'static>, ZoneError> {
    snapshot_2d(world).query(point, layers)
}

/// The zones covering `point` in `world`'s committed 3D snapshot; none when
/// zones are not installed.
#[cfg(feature = "dimension-3d")]
pub fn query_zones_3d(world: &World, point: Vec3, layers: ZoneLayerMask) -> Result<ZoneQuery3D<'static>, ZoneError> {
    snapshot_3d(world).query(point, layers)
}

/// `base` resolved against the 2D zones covering `point` in `world`.
#[cfg(feature = "dimension-2d")]
pub fn evaluate_zones_2d<T>(
    world: &World,
    point: Vec2,
    layers: ZoneLayerMask,
    binding: &ZoneType<T>,
    base: T,
) -> Result<T, ZoneError> {
    query_zones_2d(world, point, layers)?.resolve(binding, base, None)
}

/// `base` resolved against the 3D zones covering `point` in `world`.
#[cfg(feature = "dimension-3d")]
pub fn evaluate_zones_3d<T>(
    world: &World,
    point: Vec3,
    layers: ZoneLayerMask,
    binding: &ZoneType<T>,
    base: T,
) -> Result<T, ZoneError> {
    query_zones_3d(world, point, layers)?.resolve(binding, base, None)
}

/// A registry that fails a profile holding types nobody registered: the one
/// a game runs with.
pub fn runtime_zone_registry() -> ZoneOverrideRegistry {
    ZoneOverrideRegistry::new_runtime()
}

/// A registry that keeps the blocks of types nobody registered: the one the
/// editor and build tools author with.
pub fn authoring_zone_registry() -> ZoneOverrideRegistry {
    ZoneOverrideRegistry::new_authoring()
}

/// Open the registration batch of `owner`, whose commit replaces every schema
/// `owner` registered before. One batch is pending at a time.
pub fn begin_zone_registration(registry: &ZoneOverrideRegistry, owner: &str) -> Result<ZoneRegistration, ZoneError> {
    registry.begin_registration(owner)
}

/// The untyped binding of the registered override type `type_name`.
pub fn bind_zone_type(registry: &ZoneOverrideRegistry, type_name: &str) -> Result<ZoneType<SettingBlock>, ZoneError> {
    registry.bind(type_name)
}

/// Every registered schema with its resolve mode, sorted by type name.
pub fn zone_schemas(registry: &ZoneOverrideRegistry) -> Vec<(SettingSchema, ZoneResolveMode)> {
    registry.schemas()
}

/// Remove every schema `owner` registered.
pub fn unregister_zone_owner(registry: &ZoneOverrideRegistry, owner: &str) -> Result<(), ZoneError> {
    registry.unregister(owner)
}

/// Register the native schemas `records` declare as `owner`'s batch.
pub fn register_zone_schema_records(
    registry: &ZoneOverrideRegistry,
    owner: &str,
    records: &[ZoneSchemaDeclaration],
) -> Result<(), ZoneError> {
    registry.register_schema_records(owner, records)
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
