//! Zones: regions that override engine settings near a point.
//!
//! A [`Zone3D`] is a global, box or sphere region and a [`Zone2D`] a global,
//! rect or circle region, each with a priority, a blend distance and a
//! weight. Both kinds share [`ZoneProfile`]s, which hold typed overrides, one
//! per engine system that consumes zones. Each override is a plain struct
//! whose parameters are [`ZoneValue`]s; the owning system registers the type
//! with the [`ZoneOverrideRegistry`] and says, per parameter, whether it
//! lerps or steps. [`Zones::evaluate`] then blends every `Zone3D` that
//! reaches a 3D point into the system's base value, and
//! [`Zones::evaluate_2d`] every `Zone2D` that reaches a 2D point.
//!
//! The `dimension-2d` and `dimension-3d` features bring in `Zone2D` and
//! `Zone3D`. The core assumes no renderer and no audio, and a zone is not a
//! physics trigger: it is evaluated on demand, never by contact events.

#![forbid(unsafe_code)]

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod evaluate;
mod loader;
mod profile;
mod registry;
mod value;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod zone;
#[cfg(feature = "dimension-2d")]
mod zone2d;
#[cfg(feature = "dimension-3d")]
mod zone3d;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub use evaluate::Zones;
pub use loader::ZoneProfileLoader;
pub use profile::{ZoneProfile, ZoneProfileError};
pub use registry::{ZoneOverride, ZoneOverrideRegistry, ZoneParameters};
pub use value::{ZoneBlend, ZoneLerp, ZoneValue};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub use zone::profile_handle;
#[cfg(feature = "dimension-2d")]
pub use zone2d::{Zone2D, ZoneShape2D, register_zone2d_descriptor};
#[cfg(feature = "dimension-3d")]
pub use zone3d::{Zone3D, ZoneShape3D, register_zone3d_descriptor};

use acacia_ecs::World;
use acacia_loader::AssetServer;

/// Install the zone core into `world`: the override registry, the zone
/// components of the enabled dimensions (and the transforms they are placed
/// by), their node descriptors and the profile loader.
///
/// Call it after the node registry and the asset server exist. Systems that
/// consume zones register their override types with
/// [`register_zone_override`], which works before or after this call.
pub fn install(world: &mut World) {
    if world.get_resource::<ZoneOverrideRegistry>().is_none() {
        world.insert_resource(ZoneOverrideRegistry::default());
    }
    #[cfg(feature = "dimension-2d")]
    zone2d::install(world);
    #[cfg(feature = "dimension-3d")]
    zone3d::install(world);
    let loader = world.resource::<ZoneOverrideRegistry>().loader();
    if let Some(server) = world.get_resource_mut::<AssetServer>() {
        server.register_loader(loader);
    }
}

/// Register override type `T` with the world's [`ZoneOverrideRegistry`],
/// creating the registry if this is the first registration.
pub fn register_zone_override<T: ZoneOverride>(world: &mut World) {
    if world.get_resource::<ZoneOverrideRegistry>().is_none() {
        world.insert_resource(ZoneOverrideRegistry::default());
    }
    world.resource_mut::<ZoneOverrideRegistry>().register::<T>();
}

// The tests cover both dimensions and how they stay apart.
#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "tests/mod.rs"]
mod tests;
