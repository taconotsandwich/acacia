#![forbid(unsafe_code)]

extern crate self as acacia_zone;

mod error;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod evaluate;
mod field_block;
mod loader;
mod native_schemas;
#[doc(hidden)]
pub use native_schemas::__private;
mod profile;
mod profile_document;
mod registry;
mod schema;
mod value;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod zone;
#[cfg(feature = "dimension-2d")]
mod zone2d;
#[cfg(feature = "dimension-3d")]
mod zone3d;

pub use error::{ZoneError, ZoneErrorCode};
pub use field_block::ZoneFieldBlock;
pub use profile::ZoneProfile;
pub use registry::{ZoneOverride, ZoneOverrideRegistry, ZoneRegistration, ZoneType};
pub use schema::{
    ZoneEnumValue, ZoneFieldSchema, ZoneFieldValue, ZoneRange, ZoneResolveMode, ZoneSchema, ZoneValueKind,
};
pub use value::{ZoneBlend, ZoneValue};
#[cfg(feature = "dimension-2d")]
pub use zone2d::{Zone2D, ZoneShape2D, register_zone2d_descriptor};
#[cfg(feature = "dimension-3d")]
pub use zone3d::{Zone3D, ZoneShape3D, register_zone3d_descriptor};

use acacia_ecs::World;
use acacia_loader::AssetServer;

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
        let registry = world.resource::<ZoneOverrideRegistry>().clone();
        if let Some(server) = world.get_resource_mut::<AssetServer>() {
            server.register_loader(loader::ZoneProfileLoader::new(registry));
        }
    }
}

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "tests/mod.rs"]
mod tests;
