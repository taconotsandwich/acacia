use std::sync::Arc;

use acacia_core::{Entity, Vector2};
use acacia_physics_core::RigidbodyError;
use acacia_script_host::test_harness::ScriptHarness;

use crate::components::{Rigidbody2D, WorldId2D};
use crate::resources::{ForceBuffer2D, ForceEntry2D, PhysicsWorlds2D};

use crate::test_support::{Body, TestBackend};

mod declared;

/// Give `harness` physics worlds whose backends keep hand-built bodies, with
/// `built` built in world 0, and the force buffer.
fn add_physics(harness: &mut ScriptHarness, built: &[(Entity, Body)]) {
    let mut worlds =
        PhysicsWorlds2D::from_backend_factory(Arc::new(|_| Box::new(TestBackend::default())), Vector2::ZERO);
    worlds
        .get_or_default(WorldId2D(0))
        .backend_as_any_mut()
        .downcast_mut::<TestBackend>()
        .expect("the factory makes test backends")
        .bodies
        .extend(built.iter().copied());
    harness.insert_resource(worlds);
    harness.insert_resource(ForceBuffer2D::new());
}

/// What the backend of world `id` holds for the body of `entity`, if built.
fn body_in(harness: &mut ScriptHarness, id: WorldId2D, entity: Entity) -> Option<Body> {
    harness.ctx(entity, |ctx| {
        let worlds = ctx
            .resource::<PhysicsWorlds2D>()
            .expect("the harness has physics worlds");
        worlds
            .get(id)?
            .backend_as_any()
            .downcast_ref::<TestBackend>()
            .and_then(|bodies| bodies.bodies.get(&entity).copied())
    })
}

/// A harness with a rigidbody built in world 0 and an unbuilt one in world 1.
fn built_and_pending(body: Body) -> (ScriptHarness, Entity, Entity) {
    let mut harness = ScriptHarness::new();
    let built = harness.spawn();
    let pending = harness.spawn();
    harness.add_component(built, Rigidbody2D::default());
    harness.add_component(pending, Rigidbody2D::default().with_world_id(1));
    add_physics(&mut harness, &[(built, body)]);
    (harness, built, pending)
}

#[test]
fn velocities_reach_a_built_body_and_are_kept_for_an_unbuilt_one_in_its_world() {
    let (mut harness, built, pending) = built_and_pending(Body::default());

    let read = harness.ctx(pending, |ctx| {
        Rigidbody2D::set_linear_velocity(ctx, pending, Vector2::UNIT_X).unwrap();
        Rigidbody2D::set_angular_velocity(ctx, pending, 2.0).unwrap();
        Rigidbody2D::set_linear_velocity(ctx, built, Vector2::UNIT_Y).unwrap();
        Rigidbody2D::set_angular_velocity(ctx, built, -2.0).unwrap();
        (
            [
                Rigidbody2D::linear_velocity(ctx, pending),
                Rigidbody2D::linear_velocity(ctx, built),
            ],
            [
                Rigidbody2D::angular_velocity(ctx, pending),
                Rigidbody2D::angular_velocity(ctx, built),
            ],
        )
    });

    assert_eq!(read, ([Ok(Vector2::UNIT_X), Ok(Vector2::UNIT_Y)], [Ok(2.0), Ok(-2.0)]));
    assert_eq!(
        body_in(&mut harness, WorldId2D(0), built),
        Some(Body {
            linear_velocity: Vector2::UNIT_Y,
            angular_velocity: -2.0,
            asleep: false,
        })
    );
    let pending_world = harness.ctx(pending, |ctx| {
        ctx.resource::<PhysicsWorlds2D>().and_then(|worlds| {
            worlds
                .get(WorldId2D(1))
                .and_then(|physics| physics.linear_velocity(pending))
        })
    });
    assert_eq!(pending_world, Some(Vector2::UNIT_X));
}

#[test]
fn an_unbuilt_body_reads_zero_velocity_until_one_is_set() {
    let (mut harness, _, pending) = built_and_pending(Body::default());

    let read = harness.ctx(pending, |ctx| {
        (
            Rigidbody2D::linear_velocity(ctx, pending),
            Rigidbody2D::angular_velocity(ctx, pending),
        )
    });

    assert_eq!(read, (Ok(Vector2::ZERO), Ok(0.0)));
}

#[test]
fn forces_queue_in_order_for_the_next_step() {
    let (mut harness, built, pending) = built_and_pending(Body::default());
    let point = Vector2::new(1.0, 2.0);

    let queued = harness.ctx(built, |ctx| {
        Rigidbody2D::add_force(ctx, built, Vector2::UNIT_X).unwrap();
        Rigidbody2D::add_impulse(ctx, built, Vector2::UNIT_Y).unwrap();
        Rigidbody2D::add_torque(ctx, built, 3.0).unwrap();
        Rigidbody2D::add_torque_impulse(ctx, pending, -3.0).unwrap();
        Rigidbody2D::add_force_at_position(ctx, pending, -Vector2::UNIT_X, point).unwrap();
        Rigidbody2D::add_impulse_at_position(ctx, pending, -Vector2::UNIT_Y, point).unwrap();
        ctx.resource_mut::<ForceBuffer2D>()
            .expect("the harness has a force buffer")
            .drain()
    });

    assert_eq!(
        queued,
        [
            ForceEntry2D::Force {
                entity: built,
                force: Vector2::UNIT_X
            },
            ForceEntry2D::Impulse {
                entity: built,
                impulse: Vector2::UNIT_Y
            },
            ForceEntry2D::Torque {
                entity: built,
                torque: 3.0
            },
            ForceEntry2D::TorqueImpulse {
                entity: pending,
                impulse: -3.0
            },
            ForceEntry2D::ForceAtPoint {
                entity: pending,
                force: -Vector2::UNIT_X,
                point
            },
            ForceEntry2D::ImpulseAtPoint {
                entity: pending,
                impulse: -Vector2::UNIT_Y,
                point
            },
        ]
    );
}

#[test]
fn wake_up_wakes_the_built_body_and_leaves_an_unbuilt_one_awake() {
    let (mut harness, built, pending) = built_and_pending(Body {
        asleep: true,
        ..Body::default()
    });

    let woken = harness.ctx(built, |ctx| {
        [Rigidbody2D::wake_up(ctx, built), Rigidbody2D::wake_up(ctx, pending)]
    });

    assert_eq!(woken, [Ok(()), Ok(())]);
    assert_eq!(
        body_in(&mut harness, WorldId2D(0), built).map(|body| body.asleep),
        Some(false)
    );
}

#[test]
fn a_node_without_a_rigidbody_is_refused_and_nothing_is_written() {
    let (mut harness, built, _) = built_and_pending(Body::default());
    let bare = harness.spawn();
    let dead = harness.spawn();
    harness.add_component(dead, Rigidbody2D::default());
    harness.destroy(dead);

    let refused = harness.ctx(built, |ctx| {
        [bare, dead].map(|node| {
            [
                Rigidbody2D::linear_velocity(ctx, node).err(),
                Rigidbody2D::set_linear_velocity(ctx, node, Vector2::UNIT_X).err(),
                Rigidbody2D::add_torque(ctx, node, 1.0).err(),
                Rigidbody2D::wake_up(ctx, node).err(),
            ]
        })
    });
    let queued = harness.ctx(built, |ctx| ctx.resource::<ForceBuffer2D>().map(|forces| forces.len()));

    assert_eq!(refused, [[Some(RigidbodyError::MissingRigidbody); 4]; 2]);
    assert_eq!(queued, Some(0));
}

#[test]
fn a_value_that_is_not_finite_is_refused_before_it_is_written() {
    let (mut harness, built, _) = built_and_pending(Body::default());
    let nan = Vector2::new(f32::NAN, 0.0);

    let refused = harness.ctx(built, |ctx| {
        [
            Rigidbody2D::set_linear_velocity(ctx, built, nan),
            Rigidbody2D::set_angular_velocity(ctx, built, f32::INFINITY),
            Rigidbody2D::add_force(ctx, built, nan),
            Rigidbody2D::add_torque(ctx, built, f32::NAN),
            Rigidbody2D::add_impulse_at_position(ctx, built, Vector2::UNIT_X, nan),
        ]
    });

    assert_eq!(
        refused,
        [
            Err(RigidbodyError::NotFinite("velocity")),
            Err(RigidbodyError::NotFinite("angular velocity")),
            Err(RigidbodyError::NotFinite("force")),
            Err(RigidbodyError::NotFinite("torque")),
            Err(RigidbodyError::NotFinite("position")),
        ]
    );
    assert_eq!(body_in(&mut harness, WorldId2D(0), built), Some(Body::default()));
}

#[test]
fn an_app_without_physics_refuses_body_calls() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.add_component(node, Rigidbody2D::default());

    let refused = harness.ctx(node, |ctx| {
        [
            Rigidbody2D::linear_velocity(ctx, node).err(),
            Rigidbody2D::set_linear_velocity(ctx, node, Vector2::UNIT_X).err(),
            Rigidbody2D::add_force(ctx, node, Vector2::UNIT_X).err(),
            Rigidbody2D::wake_up(ctx, node).err(),
        ]
    });

    assert_eq!(refused, [Some(RigidbodyError::MissingPhysicsWorld); 4]);
}

#[test]
fn of_finds_the_rigidbody_and_writes_through_to_it() {
    let (mut harness, built, _) = built_and_pending(Body::default());
    let bare = harness.spawn();

    let (gravity, bare_has_one) = harness.ctx(built, |ctx| {
        Rigidbody2D::of(ctx, built)
            .expect("the node has a rigidbody")
            .set_gravity_scale(0.5)
            .unwrap();
        let gravity = ctx
            .get_on::<Rigidbody2D>(built)
            .map(|rigidbody| rigidbody.gravity_scale());
        (gravity, Rigidbody2D::of(ctx, bare).is_some())
    });

    assert_eq!(gravity, Some(0.5));
    assert!(!bare_has_one);
}
