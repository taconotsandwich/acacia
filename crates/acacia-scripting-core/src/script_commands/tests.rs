use super::*;
use crate::types::{FfiLight, FfiLight2D, FfiRigidbody3D};
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::World;
use glam::{Quat, Vec2, Vec3};

fn setup() -> World {
    exit_deferred();
    let _ = take_commands();
    let mut world = World::new();
    world.register_component::<acacia_ecs::hierarchy::Parent>("Parent");
    world.register_component::<acacia_ecs::hierarchy::Children>("Children");
    world.register_component::<acacia_ecs::disable::Disabled>("Disabled");
    world.register_component::<acacia_ecs::disable::DisabledByParent>("DisabledByParent");
    world
}

#[path = "tests/flush.rs"]
mod flush;
#[path = "tests/overlay_2d.rs"]
mod overlay_2d;
#[path = "tests/overlay_3d.rs"]
mod overlay_3d;
#[path = "tests/transform_2d.rs"]
mod transform_2d;
#[path = "tests/transform_3d.rs"]
mod transform_3d;
