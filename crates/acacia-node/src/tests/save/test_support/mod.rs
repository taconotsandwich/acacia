use crate::NodeDimension;
#[cfg(feature = "dimension-3d")]
pub(super) use acacia_api_desc::FieldType;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::Entity;
pub(super) use acacia_ecs::World;
pub(super) use acacia_ecs::hierarchy::{Children, Parent};
#[cfg(feature = "dimension-3d")]
pub(super) use acacia_ecs::transform3d::Transform3D;
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
pub(super) use glam::Vec2;
#[cfg(feature = "dimension-3d")]
pub(super) use glam::{Quat, Vec3};
pub(super) use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
#[component(enableable)]
pub(super) struct Speed {
    pub(super) value: f32,
}

pub(super) fn setup_world() -> World {
    let mut world = World::new();
    #[cfg(feature = "dimension-3d")]
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<NodeDimension>("NodeDimension");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<Speed>("Speed");
    world
}

/// Spawn a 3D node: stamps the authoritative `NodeDimension::D3` marker and
/// the matching `Transform3D`, mirroring `create_node` for tests that
/// need a specific transform.
#[cfg(feature = "dimension-3d")]
pub(super) fn spawn_3d(world: &mut World, transform: Transform3D) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, NodeDimension::D3);
    world.add_component(entity, transform);
    entity
}
