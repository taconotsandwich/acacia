use acacia_core::{Entity, Quaternion, Vector3};
use acacia_ecs::transform3d::Transform3D;
use acacia_physics_core::RigidbodyError;
use acacia_script_host::test_harness::ScriptHarness;

use crate::components::Rigidbody3D;
use crate::resources::{ForceBuffer3D, ForceEntry3D, PhysicsWorld3D};

use crate::test_support::{Body, TestBackend};

mod declared;

/// Give `harness` a physics world whose backend has built the bodies in
/// `built`, and the force buffer.
fn add_physics(harness: &mut ScriptHarness, built: &[(Entity, Body)]) {
    let mut bodies = TestBackend::default();
    bodies.bodies.extend(built.iter().copied());
    harness.insert_resource(PhysicsWorld3D::from_backend(Box::new(bodies)));
    harness.insert_resource(ForceBuffer3D::new());
}

/// What the backend holds for the built body of `entity`.
fn built_body(harness: &mut ScriptHarness, entity: Entity) -> Body {
    harness.ctx(entity, |ctx| {
        let physics = ctx
            .resource::<PhysicsWorld3D>()
            .expect("the harness has a physics world");
        physics
            .backend_as_any()
            .downcast_ref::<TestBackend>()
            .and_then(|bodies| bodies.bodies.get(&entity).copied())
            .expect("the body is built")
    })
}

/// A harness with a built and an unbuilt rigidbody, in that order.
fn built_and_pending(body: Body) -> (ScriptHarness, Entity, Entity) {
    let mut harness = ScriptHarness::new();
    let built = harness.spawn();
    let pending = harness.spawn();
    harness.add_component(built, Rigidbody3D::default());
    harness.add_component(pending, Rigidbody3D::default());
    add_physics(&mut harness, &[(built, body)]);
    (harness, built, pending)
}

#[test]
fn velocities_reach_a_built_body_and_are_kept_for_an_unbuilt_one() {
    let (mut harness, built, pending) = built_and_pending(Body::default());

    let read = harness.ctx(pending, |ctx| {
        Rigidbody3D::set_linear_velocity(ctx, pending, Vector3::UNIT_X).unwrap();
        Rigidbody3D::set_angular_velocity(ctx, pending, Vector3::UNIT_Y).unwrap();
        Rigidbody3D::set_linear_velocity(ctx, built, Vector3::UNIT_Z).unwrap();
        Rigidbody3D::set_angular_velocity(ctx, built, -Vector3::UNIT_Z).unwrap();
        [
            Rigidbody3D::linear_velocity(ctx, pending),
            Rigidbody3D::angular_velocity(ctx, pending),
            Rigidbody3D::linear_velocity(ctx, built),
            Rigidbody3D::angular_velocity(ctx, built),
        ]
    });

    assert_eq!(
        read,
        [
            Ok(Vector3::UNIT_X),
            Ok(Vector3::UNIT_Y),
            Ok(Vector3::UNIT_Z),
            Ok(-Vector3::UNIT_Z)
        ]
    );
    let body = built_body(&mut harness, built);
    assert_eq!(
        (body.linear_velocity, body.angular_velocity),
        (Vector3::UNIT_Z, -Vector3::UNIT_Z)
    );
}

#[test]
fn an_unbuilt_body_reads_zero_velocity_until_one_is_set() {
    let (mut harness, _, pending) = built_and_pending(Body::default());

    let read = harness.ctx(pending, |ctx| {
        [
            Rigidbody3D::linear_velocity(ctx, pending),
            Rigidbody3D::angular_velocity(ctx, pending),
        ]
    });

    assert_eq!(read, [Ok(Vector3::ZERO), Ok(Vector3::ZERO)]);
}

#[test]
fn forces_queue_in_order_for_the_next_step() {
    let (mut harness, built, pending) = built_and_pending(Body::default());
    let point = Vector3::new(1.0, 2.0, 3.0);

    let queued = harness.ctx(built, |ctx| {
        Rigidbody3D::add_force(ctx, built, Vector3::UNIT_X).unwrap();
        Rigidbody3D::add_impulse(ctx, built, Vector3::UNIT_Y).unwrap();
        Rigidbody3D::add_torque(ctx, built, Vector3::UNIT_Z).unwrap();
        Rigidbody3D::add_torque_impulse(ctx, pending, -Vector3::UNIT_X).unwrap();
        Rigidbody3D::add_force_at_position(ctx, pending, -Vector3::UNIT_Y, point).unwrap();
        Rigidbody3D::add_impulse_at_position(ctx, pending, -Vector3::UNIT_Z, point).unwrap();
        ctx.resource_mut::<ForceBuffer3D>()
            .expect("the harness has a force buffer")
            .drain()
    });

    assert_eq!(
        queued,
        [
            ForceEntry3D::Force {
                entity: built,
                force: Vector3::UNIT_X
            },
            ForceEntry3D::Impulse {
                entity: built,
                impulse: Vector3::UNIT_Y
            },
            ForceEntry3D::Torque {
                entity: built,
                torque: Vector3::UNIT_Z
            },
            ForceEntry3D::TorqueImpulse {
                entity: pending,
                impulse: -Vector3::UNIT_X
            },
            ForceEntry3D::ForceAtPoint {
                entity: pending,
                force: -Vector3::UNIT_Y,
                point
            },
            ForceEntry3D::ImpulseAtPoint {
                entity: pending,
                impulse: -Vector3::UNIT_Z,
                point
            },
        ]
    );
}

#[test]
fn kinematic_moves_reach_the_built_body() {
    let (mut harness, built, _) = built_and_pending(Body::default());
    let turn = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, 0.5);

    harness.ctx(built, |ctx| {
        Rigidbody3D::move_position(ctx, built, Vector3::new(4.0, 5.0, 6.0)).unwrap();
        Rigidbody3D::move_rotation(ctx, built, turn).unwrap();
    });

    let body = built_body(&mut harness, built);
    assert_eq!(body.target_position, Some(Vector3::new(4.0, 5.0, 6.0)));
    assert_eq!(body.target_rotation, Some(turn));
}

#[test]
fn mass_and_center_of_mass_come_from_the_body_or_stand_in_before_it_is_built() {
    let mut harness = ScriptHarness::new();
    let built = harness.spawn();
    let overridden = harness.spawn();
    let plain = harness.spawn();
    harness.add_component(built, Rigidbody3D::default());
    harness.add_component(
        overridden,
        Rigidbody3D::default().with_mass_override(Some(3.0)).unwrap(),
    );
    harness.add_component(plain, Rigidbody3D::default());
    harness.add_component(
        overridden,
        Transform3D::identity().with_local_position(Vector3::new(1.0, 2.0, 3.0)),
    );
    add_physics(
        &mut harness,
        &[(
            built,
            Body {
                mass: 5.0,
                center_of_mass: Vector3::splat(9.0),
                ..Body::default()
            },
        )],
    );

    let read = harness.ctx(built, |ctx| {
        [built, overridden, plain].map(|node| (Rigidbody3D::mass(ctx, node), Rigidbody3D::center_of_mass(ctx, node)))
    });

    assert_eq!(
        read,
        [
            (Ok(5.0), Ok(Vector3::splat(9.0))),
            (Ok(3.0), Ok(Vector3::new(1.0, 2.0, 3.0))),
            (Ok(1.0), Ok(Vector3::ZERO)),
        ]
    );
}

#[test]
fn sleep_stops_a_body_and_waking_it_lets_it_move() {
    let (mut harness, built, pending) = built_and_pending(Body {
        linear_velocity: Vector3::UNIT_X,
        ..Body::default()
    });

    let read = harness.ctx(pending, |ctx| {
        Rigidbody3D::set_linear_velocity(ctx, pending, Vector3::UNIT_X).unwrap();
        Rigidbody3D::sleep(ctx, pending).unwrap();
        Rigidbody3D::sleep(ctx, built).unwrap();
        let asleep = [
            Rigidbody3D::is_sleeping(ctx, pending),
            Rigidbody3D::is_sleeping(ctx, built),
            Ok(Rigidbody3D::linear_velocity(ctx, pending) == Ok(Vector3::ZERO)),
            Ok(Rigidbody3D::linear_velocity(ctx, built) == Ok(Vector3::ZERO)),
        ];
        Rigidbody3D::wake_up(ctx, pending).unwrap();
        Rigidbody3D::wake_up(ctx, built).unwrap();
        let awake = [
            Rigidbody3D::is_sleeping(ctx, pending),
            Rigidbody3D::is_sleeping(ctx, built),
        ];
        (asleep, awake)
    });

    assert_eq!(read, ([Ok(true); 4], [Ok(false); 2]));
}

#[test]
fn a_node_without_a_rigidbody_is_refused_and_nothing_is_written() {
    let (mut harness, built, _) = built_and_pending(Body::default());
    let bare = harness.spawn();
    let dead = harness.spawn();
    harness.add_component(dead, Rigidbody3D::default());
    harness.destroy(dead);

    let refused = harness.ctx(built, |ctx| {
        [bare, dead].map(|node| {
            [
                Rigidbody3D::linear_velocity(ctx, node).err(),
                Rigidbody3D::set_linear_velocity(ctx, node, Vector3::UNIT_X).err(),
                Rigidbody3D::add_force(ctx, node, Vector3::UNIT_X).err(),
                Rigidbody3D::mass(ctx, node).err(),
                Rigidbody3D::center_of_mass(ctx, node).err(),
                Rigidbody3D::sleep(ctx, node).err(),
            ]
        })
    });
    let queued = harness.ctx(built, |ctx| ctx.resource::<ForceBuffer3D>().map(|forces| forces.len()));

    assert_eq!(refused, [[Some(RigidbodyError::MissingRigidbody); 6]; 2]);
    assert_eq!(queued, Some(0));
}

#[test]
fn a_value_that_is_not_finite_is_refused_before_it_is_written() {
    let (mut harness, built, _) = built_and_pending(Body::default());
    let nan = Vector3::new(f32::NAN, 0.0, 0.0);

    let refused = harness.ctx(built, |ctx| {
        [
            Rigidbody3D::set_linear_velocity(ctx, built, nan),
            Rigidbody3D::set_angular_velocity(ctx, built, nan),
            Rigidbody3D::add_force(ctx, built, nan),
            Rigidbody3D::add_force_at_position(ctx, built, Vector3::UNIT_X, nan),
            Rigidbody3D::move_position(ctx, built, nan),
            Rigidbody3D::move_rotation(ctx, built, Quaternion::new(0.0, 0.0, 0.0, 0.0)),
            Rigidbody3D::move_rotation(ctx, built, Quaternion::new(f32::NAN, 0.0, 0.0, 1.0)),
        ]
    });

    assert_eq!(
        refused,
        [
            Err(RigidbodyError::NotFinite("velocity")),
            Err(RigidbodyError::NotFinite("angular velocity")),
            Err(RigidbodyError::NotFinite("force")),
            Err(RigidbodyError::NotFinite("position")),
            Err(RigidbodyError::NotFinite("target position")),
            Err(RigidbodyError::ZeroRotation("target rotation")),
            Err(RigidbodyError::NotFinite("target rotation")),
        ]
    );
    assert_eq!(built_body(&mut harness, built), Body::default());
}

#[test]
fn an_app_without_physics_refuses_body_calls() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.add_component(node, Rigidbody3D::default());

    let refused = harness.ctx(node, |ctx| {
        [
            Rigidbody3D::linear_velocity(ctx, node).err(),
            Rigidbody3D::set_linear_velocity(ctx, node, Vector3::UNIT_X).err(),
            Rigidbody3D::add_force(ctx, node, Vector3::UNIT_X).err(),
            Rigidbody3D::is_sleeping(ctx, node).err(),
        ]
    });

    assert_eq!(refused, [Some(RigidbodyError::MissingPhysicsWorld); 4]);
}
