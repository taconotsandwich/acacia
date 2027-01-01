use super::*;
use acacia_app::App;
use acacia_core::engine::ToGlam;
use acacia_core::{BVec2, BodyType, Entity, PhysicsEventPhase, Vector2};
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, FixedTimestep, Transform2D, WorldTransform2D};
use acacia_node::{NodeDimension, NodePlugin};

use acacia_physics2d::app_ext::AppPhysicsExt2D;
use acacia_physics2d::components::{
    Collider2D, ColliderShape2D, Interpolation, PrevWorldTransform2D, Rigidbody2D, WorldId2D,
};
use acacia_physics2d::events::{CollisionEvent2D, TriggerEvent2D};
use acacia_physics2d::queries::PhysicsQueryFilter2D;
use acacia_physics2d::resources::{ForceBuffer2D, PhysicsSettings2D, PhysicsWorlds2D, SimulationMode};

use crate::backend::RapierBackend2D;

fn circle(radius: f32) -> Collider2D {
    Collider2D::default()
        .with_shape(ColliderShape2D::circle(radius))
        .unwrap()
}

fn rect(half_extents: Vector2) -> Collider2D {
    Collider2D::default()
        .with_shape(ColliderShape2D::box_shape(half_extents))
        .unwrap()
}

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(PhysicsPlugin2D);
    app.world.register_component::<Transform2D>("Transform2D");
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    app
}

fn local(pos: Vector2) -> Transform2D {
    Transform2D::identity().with_local_position(pos)
}

fn global(pos: Vector2) -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(pos.to_glam(), 0.0, Vector2::ONE.to_glam())
}

fn spawn_dynamic(app: &mut App, pos: Vector2) -> Entity {
    // A dynamic body needs a collider for rapier to assign it mass — a body
    // with no collider has zero mass and won't respond to gravity / forces.
    let e = app.world.spawn();
    app.world.insert(e, Rigidbody2D::default());
    app.world.insert(e, circle(0.5));
    app.world.insert(e, local(pos));
    app.world.insert(e, global(pos));
    e
}

fn body_pos(app: &App, e: Entity) -> Vector2 {
    app.world
        .get_component::<WorldTransform2D>(e)
        .map(|gt| gt.position())
        .unwrap_or(Vector2::ZERO)
}

fn body_rot(app: &App, e: Entity) -> f32 {
    app.world
        .get_component::<WorldTransform2D>(e)
        .map(|gt| gt.rotation())
        .unwrap_or(0.0)
}

// -------------------------------------------------------------------
// Plugin / setup
// -------------------------------------------------------------------

include!("registration.rs");
include!("dynamics.rs");
include!("writeback.rs");
include!("simulation.rs");
include!("events.rs");
include!("queries.rs");
include!("layers.rs");
include!("enablement.rs");
include!("unbuilt_bodies.rs");
mod character;

#[test]
fn inspection_provider_captures_2d_bodies_colliders_joints_and_step_stats() {
    use acacia_inspection::{InspectionRegistry, InspectionRequest, PlaySessionId};
    use acacia_physics_core::inspection::{PHYSICS_INSPECTION_DOMAIN, decode_physics_inspection};
    use acacia_physics2d::components::{Joint2D, JointKind2D};

    let mut app = make_app();
    app.add_resource(FixedTimestep {
        fixed_delta_secs: DEFAULT_FIXED_DELTA_SECS,
        delta_secs: DEFAULT_FIXED_DELTA_SECS,
        max_iterations: 1,
        ..FixedTimestep::new()
    });
    let a = spawn_dynamic(&mut app, Vector2::ZERO);
    let b = spawn_dynamic(&mut app, Vector2::new(2.0, 0.0));
    let joint = app.world.spawn();
    app.world.insert(
        joint,
        Joint2D::default()
            .with_body_a(a)
            .with_body_b(b)
            .with_kind(JointKind2D::Fixed)
            .unwrap(),
    );

    app.update();

    let registry = InspectionRegistry::from_world(&app.world);
    let session = PlaySessionId::fresh();
    let reply = registry
        .answer_capture(
            Some(session),
            1,
            InspectionRequest {
                session,
                domain: PHYSICS_INSPECTION_DOMAIN.to_owned(),
                query: Vec::new(),
            },
            &app.world,
        )
        .expect("expected capture reply");
    let snapshot = decode_physics_inspection(&reply.records[0].payload).expect("decode physics inspection");
    let dim2 = snapshot.dim2.expect("dim2 snapshot");
    assert_eq!(dim2.dimension, 2);
    assert_eq!(dim2.total_bodies, 2);
    assert_eq!(dim2.active_bodies + dim2.sleeping_bodies, dim2.total_bodies);
    assert_eq!(dim2.colliders, 2);
    assert_eq!(dim2.joints, 1);
    assert!(dim2.step.steps >= 1);
    assert_eq!(dim2.worlds.len(), 1);
}
