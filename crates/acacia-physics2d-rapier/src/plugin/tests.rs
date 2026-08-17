use super::*;
use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::{FixedTimestep, GlobalTransform2D, LocalTransform2D, DEFAULT_FIXED_DELTA_SECS};
use acacia_node::{NodeDimension, NodePlugin};
use glam::{BVec2, Vec2};

use acacia_physics2d::app_ext::{AppPhysicsExt2D, AppQueriesExt2D};
use acacia_physics2d::components::{
    BodyType2D, Collider2D, ForceMode2D, Interpolation2D, PrevGlobalTransform2D, Rigidbody2D,
    WorldId2D,
};
use acacia_physics2d::events::{
    CollisionEvent2D, CollisionEventKind2D, TriggerEvent2D, TriggerEventKind2D,
};
use acacia_physics2d::layers::{CollisionMatrix2D, Layers2D};
use acacia_physics2d::queries::{OverlapHit2D, PhysicsHit2D, PhysicsQuery2D, QueryShape2D};
use acacia_physics2d::resources::{
    ForceBuffer2D, PhysicsConfig2D, PhysicsWorlds2D, SimulationMode2D,
};

use crate::backend::RapierBackend2D;

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(PhysicsPlugin2D);
    app.world
        .register_component::<LocalTransform2D>("LocalTransform2D");
    app.world
        .register_component::<GlobalTransform2D>("GlobalTransform2D");
    app
}

fn local(pos: Vec2) -> LocalTransform2D {
    LocalTransform2D {
        position: pos,
        rotation: 0.0,
        scale: Vec2::ONE,
    }
}

fn global(pos: Vec2) -> GlobalTransform2D {
    GlobalTransform2D {
        position: pos,
        rotation: 0.0,
        scale: Vec2::ONE,
    }
}

fn spawn_dynamic(app: &mut App, pos: Vec2) -> Entity {
    // A dynamic body needs a collider for rapier to assign it mass — a body
    // with no collider has zero mass and won't respond to gravity / forces.
    let e = app.world.spawn();
    app.world.insert(e, Rigidbody2D::default());
    app.world.insert(e, Collider2D::circle(0.5));
    app.world.insert(e, local(pos));
    app.world.insert(e, global(pos));
    e
}

fn body_pos(app: &App, e: Entity) -> Vec2 {
    app.world
        .get_component::<GlobalTransform2D>(e)
        .map(|gt| gt.position)
        .unwrap_or(Vec2::ZERO)
}

fn body_rot(app: &App, e: Entity) -> f32 {
    app.world
        .get_component::<GlobalTransform2D>(e)
        .map(|gt| gt.rotation)
        .unwrap_or(0.0)
}

// -------------------------------------------------------------------
// Plugin / setup
// -------------------------------------------------------------------

include!("tests/registration.rs");
include!("tests/dynamics.rs");
include!("tests/writeback.rs");
include!("tests/simulation.rs");
include!("tests/events.rs");
include!("tests/queries.rs");
include!("tests/layers.rs");
