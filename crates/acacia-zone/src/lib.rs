#![forbid(unsafe_code)]

pub mod script;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

extern crate self as acacia_zone;

mod error;
mod evaluate;
mod field_block;
#[cfg(feature = "dimension-2d")]
mod geometry2d;
#[cfg(feature = "dimension-3d")]
mod geometry3d;
mod layer_mask;
mod loader;
mod native_schemas;
#[doc(hidden)]
pub use native_schemas::__private;
mod profile;
mod profile_document;
mod query;
mod registry;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod resolve;
mod schema;
mod snapshot;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod validation;
mod value;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod zone;
#[cfg(feature = "dimension-2d")]
mod zone2d;
#[cfg(feature = "dimension-3d")]
mod zone3d;

pub use error::{ZoneError, ZoneErrorCode};
pub use field_block::ZoneFieldBlock;
#[cfg(feature = "dimension-2d")]
#[doc(hidden)]
pub use geometry2d::PlacedZone2D;
#[cfg(feature = "dimension-2d")]
pub use geometry2d::{ZoneBounds2D, ZoneGeometry2D, ZoneProjection2D, ZoneShape2D};
#[cfg(feature = "dimension-3d")]
#[doc(hidden)]
pub use geometry3d::PlacedZone3D;
#[cfg(feature = "dimension-3d")]
pub use geometry3d::{ZoneBounds3D, ZoneGeometry3D, ZoneProjection3D, ZoneShape3D};
pub use layer_mask::ZoneLayerMask;
pub use profile::ZoneProfile;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[doc(hidden)]
pub use query::RawZoneRow;
pub use query::{ZoneContribution, ZoneDimension, ZoneQuery, ZoneQueryBuffer};
#[cfg(feature = "dimension-2d")]
pub use query::{ZoneQuery2D, ZoneSnapshot2D};
#[cfg(feature = "dimension-3d")]
pub use query::{ZoneQuery3D, ZoneSnapshot3D};
pub use registry::{ZoneOverride, ZoneOverrideRegistry, ZoneRegistration, ZoneType};
pub use schema::{
    ZoneEnumValue, ZoneFieldSchema, ZoneFieldValue, ZoneRange, ZoneResolveMode, ZoneSchema, ZoneValueKind,
};
pub use value::{ZoneBlend, ZoneValue};
#[cfg(feature = "dimension-2d")]
pub use zone2d::Zone2D;
#[cfg(feature = "dimension-3d")]
pub use zone3d::Zone3D;

use acacia_ecs::World;
use acacia_loader::AssetServer;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_node::NodeComponentRegistry;

pub struct Zones;

impl Zones {
    pub fn install(world: &mut World) {
        if world.get_resource::<ZoneOverrideRegistry>().is_none() {
            world.insert_resource(ZoneOverrideRegistry::default());
        }
        #[cfg(feature = "dimension-2d")]
        zone2d::install(world);
        #[cfg(feature = "dimension-3d")]
        zone3d::install(world);
        snapshot::ZonesState::install(world);
        let registry = world.resource::<ZoneOverrideRegistry>().clone();
        if let Some(server) = world.get_resource_mut::<AssetServer>() {
            server.register_loader(loader::ZoneProfileLoader::new(registry));
        }
    }

    #[cfg(feature = "dimension-2d")]
    #[doc(hidden)]
    pub fn register_zone_2d_descriptor(registry: &mut NodeComponentRegistry) {
        zone2d::register(registry);
    }

    #[cfg(feature = "dimension-3d")]
    #[doc(hidden)]
    pub fn register_zone_3d_descriptor(registry: &mut NodeComponentRegistry) {
        zone3d::register(registry);
    }
}

#[cfg(all(test, feature = "dimension-2d"))]
#[path = "tests/geometry2d.rs"]
mod geometry2d_tests;

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "tests/geometry3d.rs"]
mod geometry3d_tests;

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "tests/mod.rs"]
mod tests;
