//! 3D ECS baking helpers for the shared navigation world.

use acacia_ecs::World;

use acacia_navigation_core::bake::{BakeError, NavMeshBakeSettings, NavMeshBuilder3D};
use acacia_navigation_core::config::NavigationConfig;
use acacia_navigation_core::resources::NavigationWorld;

use crate::bake::add_area_modifiers_from_world;

/// Collect ECS-authored off-mesh links and 3D area modifiers, then bake all
/// configured agent types into the shared navigation world.
pub fn bake_all_from_world(
    nav_world: &mut NavigationWorld,
    world: &World,
    builder: &mut NavMeshBuilder3D,
    config: &NavigationConfig,
    settings: &NavMeshBakeSettings,
) -> Vec<(u32, Result<(), BakeError>)> {
    builder.add_off_mesh_links_from_world(world);
    add_area_modifiers_from_world(builder, world);
    nav_world.bake_all_from_config(builder, config, settings)
}
