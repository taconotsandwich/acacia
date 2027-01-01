use std::sync::Arc;

use acacia_core::{Entity, PhysicsEventPhase};
use acacia_physics_core::PhysicsLiveEntities;
use acacia_physics2d::backend::PhysicsBackend2D;
use acacia_physics2d::components::{ColliderShape2D, Rigidbody2D};
use acacia_physics2d::{PhysicsWorld2D, PhysicsWorlds2D, WorldId2D};
use smallvec::SmallVec;

use super::*;

fn circle(radius: f32) -> Collider2D {
    Collider2D::default()
        .with_shape(ColliderShape2D::circle(radius))
        .unwrap()
}

/// A polygon collider as a file may bring it in, its outline unchecked.
fn polygon(vertices: Vec<Vector2>) -> Collider2D {
    let mut collider = Collider2D::default();
    acacia_physics2d::engine::apply_set_collider_shape(&mut collider, ColliderShape2D::polygon(vertices));
    collider
}

include!("tests.rs");

mod classification;
mod core;
mod polygons;
