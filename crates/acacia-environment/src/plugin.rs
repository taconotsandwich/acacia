use acacia_app::{App, Plugin};
use acacia_node::NodeComponentRegistry;

use crate::node_descriptor::register_atmosphere_descriptor;
use crate::Atmosphere;

/// Registers the environment components with the world and, when the app
/// loads nodes, their authoring descriptors.
pub struct EnvironmentPlugin;

impl Plugin for EnvironmentPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_component::<Atmosphere>("Atmosphere");
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_atmosphere_descriptor(registry);
        }
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
