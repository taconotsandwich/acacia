use super::*;
#[cfg(feature = "dimension-2d")]
use crate::types::FfiLight2D;
#[cfg(feature = "dimension-3d")]
use crate::types::{FfiLight, FfiRigidbody3D};
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::World;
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
    world.register_component::<acacia_ecs::disable::DisabledByParent>("DisabledByParent");
    world
}

#[path = "deferred_value_drop.rs"]
mod deferred_value_drop;
#[path = "flush.rs"]
mod flush;
#[cfg(feature = "dimension-2d")]
#[path = "overlay_2d.rs"]
mod overlay_2d;
#[cfg(feature = "dimension-3d")]
#[path = "overlay_3d.rs"]
mod overlay_3d;
#[cfg(feature = "dimension-2d")]
#[path = "transform_2d.rs"]
mod transform_2d;
#[cfg(feature = "dimension-3d")]
#[path = "transform_3d.rs"]
mod transform_3d;
