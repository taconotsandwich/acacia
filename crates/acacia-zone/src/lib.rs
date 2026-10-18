//! Zones: regions that override engine settings near a point.
//!
//! A [`Zone3D`] is a global, box or sphere region with a priority, a blend
//! distance and a weight. Its [`ZoneProfile`] holds typed overrides, one per
//! engine system that consumes zones. Each override is a plain struct whose
//! parameters are [`ZoneValue`]s; the owning system registers the type with
//! the [`ZoneOverrideRegistry`] and says, per parameter, whether it lerps or
//! steps. [`Zones::evaluate`] then blends every zone that reaches a point
//! into the system's base value.
//!
//! The core assumes no renderer and no audio, and a zone is not a physics
//! trigger: it is evaluated on demand, never by contact events.

mod evaluate;
mod loader;
mod profile;
mod registry;
mod value;
mod zone;

pub use evaluate::Zones;
pub use loader::ZoneProfileLoader;
pub use profile::{ZoneProfile, ZoneProfileError};
pub use registry::{ZoneOverride, ZoneOverrideRegistry, ZoneParameters};
pub use value::{ZoneBlend, ZoneLerp, ZoneValue};
pub use zone::{register_zone_descriptor, Zone3D, ZoneShape};

use acacia_ecs::{GlobalTransform3D, World};
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;

/// Install the zone core into `world`: the override registry, the `Zone3D`
/// component (and the transform it is placed by), its node descriptor and
/// the profile loader.
///
/// Call it after the node registry and the asset server exist. Systems that
/// consume zones register their override types with
/// [`register_zone_override`], which works before or after this call.
pub fn install(world: &mut World) {
    if world.get_resource::<ZoneOverrideRegistry>().is_none() {
        world.insert_resource(ZoneOverrideRegistry::default());
    }
    world.register_component::<Zone3D>("Zone3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    if let Some(registry) = world.get_resource_mut::<NodeComponentRegistry>() {
        register_zone_descriptor(registry);
    }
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

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
