use std::sync::Arc;

use acacia_core::{Entity, PhysicsEventPhase};
use acacia_physics_core::PhysicsLiveEntities;
use acacia_physics2d::backend::PhysicsBackend2D;
use acacia_physics2d::components::{ColliderShape2D, Rigidbody2D};
use acacia_physics2d::events::JointBrokenEvent2D;
use acacia_physics2d::{PhysicsWorld2D, PhysicsWorlds2D, WorldId2D};
use smallvec::SmallVec;

use super::*;

fn circle(radius: f32) -> Collider2D {
    Collider2D::default().with_shape(ColliderShape2D::Circle { radius })
}

fn polygon(vertices: Vec<Vector2>) -> Collider2D {
    Collider2D::default().with_shape(ColliderShape2D::Polygon { vertices })
}

include!("tests.rs");

mod classification;
mod core;
mod polygons;
