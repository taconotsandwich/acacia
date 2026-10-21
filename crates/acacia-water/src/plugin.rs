use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;

use crate::node_descriptor::register_water_surface_descriptor;
use crate::surfaces::{update_water_surfaces, WATER_SURFACES_SET};
use crate::{WaterSurface, WaterSurfaces};

/// Registers the water surface with the world and, when the app loads
/// nodes, its authoring descriptor, and keeps the world's
/// [`WaterSurfaces`] moving on the fixed clock.
pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_component::<WaterSurface>("WaterSurface");
        app.world.insert_resource(WaterSurfaces::default());
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_water_surface_descriptor(registry);
        }
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            WATER_SURFACES_SET,
            update_water_surfaces,
        );
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
