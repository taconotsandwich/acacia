use super::*;
use acacia_ecs::World;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::Transform3D;
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(feature = "dimension-3d")]
use glam::{Quat, Vec3};

fn setup() -> World {
    exit_deferred();
    let _ = take_commands();
    let mut world = World::new();
    world.register_component::<acacia_ecs::hierarchy::Parent>("Parent");
    world.register_component::<acacia_ecs::hierarchy::Children>("Children");
    world.register_component::<acacia_ecs::disable::Disabled>("Disabled");
    world
}

#[path = "deferred_value_drop.rs"]
mod deferred_value_drop;
#[path = "flush.rs"]
mod flush;
#[cfg(feature = "dimension-3d")]
#[path = "overlay3d.rs"]
mod overlay3d;
#[path = "overlay_capacity.rs"]
mod overlay_capacity;
#[cfg(feature = "dimension-2d")]
#[path = "transform2d.rs"]
mod transform2d;
#[cfg(feature = "dimension-3d")]
#[path = "transform3d.rs"]
mod transform3d;
