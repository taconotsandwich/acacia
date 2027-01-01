use super::*;
use acacia_core::Vector3;
use acacia_core::engine::ToGlam;

fn physics(app: &mut App) -> acacia_ecs::MutRef<'_, PhysicsWorld3D> {
    app.world.resource_mut::<PhysicsWorld3D>()
}

/// A body that nothing slows down: no gravity, no damping and no collider.
fn spawn_free(app: &mut App, position: Vector3) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        Rigidbody3D::default()
            .with_gravity_scale(0.0)
            .unwrap()
            .with_angular_damping(0.0)
            .unwrap(),
    );
    app.world.add_component(entity, make_transform(position));
    app.world.add_component(entity, make_global_transform(position));
    entity
}

fn position(app: &App, entity: Entity) -> Vector3 {
    app.world.get_component::<WorldTransform3D>(entity).unwrap().position()
}

#[test]
fn a_velocity_set_before_the_body_is_built_moves_it_from_the_first_step() {
    let mut app = ticking_app();
    let entity = spawn_free(&mut app, Vector3::ZERO);
    let mut physics = physics(&mut app);
    assert_eq!(physics.linear_velocity(entity), None);
    assert_eq!(physics.angular_velocity(entity), None);
    physics.set_linear_velocity(entity, Vector3::UNIT_X);
    physics.set_angular_velocity(entity, Vector3::UNIT_Y);
    assert_eq!(physics.linear_velocity(entity), Some(Vector3::UNIT_X));
    assert_eq!(physics.angular_velocity(entity), Some(Vector3::UNIT_Y));

    app.update();

    let physics = app.world.resource::<PhysicsWorld3D>();
    assert!(physics.has_body(entity));
    assert_eq!(physics.linear_velocity(entity), Some(Vector3::UNIT_X));
    assert_eq!(physics.angular_velocity(entity), Some(Vector3::UNIT_Y));
    assert!(position(&app, entity).x > 0.0);
}

#[test]
fn a_kept_velocity_is_applied_once() {
    let mut app = ticking_app();
    let entity = spawn_free(&mut app, Vector3::ZERO);
    physics(&mut app).set_linear_velocity(entity, Vector3::UNIT_X);
    app.update();

    app.world.set_component_enabled::<Rigidbody3D>(entity, false);
    app.update();
    assert!(!physics(&mut app).has_body(entity));
    app.world.set_component_enabled::<Rigidbody3D>(entity, true);
    app.update();

    assert_eq!(physics(&mut app).linear_velocity(entity), Some(Vector3::ZERO));
}

#[test]
fn a_velocity_set_on_a_disabled_body_waits_until_it_is_enabled() {
    let mut app = ticking_app();
    let bare = spawn_free(&mut app, Vector3::ZERO);
    let solid = spawn_free(&mut app, Vector3::new(5.0, 0.0, 0.0));
    app.world.add_component(solid, sphere_collider(0.5));
    let built = spawn_free(&mut app, Vector3::new(-5.0, 0.0, 0.0));
    app.world.add_component(built, sphere_collider(0.5));
    for entity in [bare, solid] {
        app.world.set_component_enabled::<Rigidbody3D>(entity, false);
        physics(&mut app).set_linear_velocity(entity, Vector3::UNIT_X);
    }
    app.update();
    assert!(!physics(&mut app).has_body(bare));
    assert!(
        physics(&mut app).has_body(solid),
        "its collider stands as a static body"
    );
    for entity in [bare, solid] {
        assert_eq!(physics(&mut app).linear_velocity(entity), Some(Vector3::UNIT_X));
        physics(&mut app).set_linear_velocity(entity, Vector3::UNIT_Y);
        physics(&mut app).set_angular_velocity(entity, Vector3::UNIT_Z);
    }
    app.update();
    for entity in [bare, solid] {
        assert_eq!(physics(&mut app).linear_velocity(entity), Some(Vector3::UNIT_Y));
        assert_eq!(physics(&mut app).angular_velocity(entity), Some(Vector3::UNIT_Z));
        app.world.set_component_enabled::<Rigidbody3D>(entity, true);
    }
    assert_eq!(position(&app, solid), Vector3::new(5.0, 0.0, 0.0));
    physics(&mut app).set_linear_velocity(built, Vector3::UNIT_Y);
    physics(&mut app).set_angular_velocity(built, Vector3::UNIT_Z);

    app.update();

    for entity in [bare, solid] {
        assert_eq!(physics(&mut app).linear_velocity(entity), Some(Vector3::UNIT_Y));
        assert!(position(&app, entity).y > 0.0);
    }
    assert_eq!(physics(&mut app).angular_velocity(bare), Some(Vector3::UNIT_Z));
    let spin_of_a_built_body = physics(&mut app).angular_velocity(built);
    assert_eq!(
        physics(&mut app).angular_velocity(solid),
        spin_of_a_built_body,
        "an enabled body spins like one that was built before its velocity was set"
    );
}

#[test]
fn a_kept_velocity_goes_with_the_rigidbody_or_its_entity() {
    let mut app = ticking_app();
    let stripped = spawn_free(&mut app, Vector3::ZERO);
    let gone = spawn_free(&mut app, Vector3::new(5.0, 0.0, 0.0));
    let kept = spawn_free(&mut app, Vector3::new(10.0, 0.0, 0.0));
    for entity in [stripped, gone, kept] {
        app.world.set_component_enabled::<Rigidbody3D>(entity, false);
        physics(&mut app).set_linear_velocity(entity, Vector3::UNIT_X);
    }
    app.world.remove_component::<Rigidbody3D>(stripped);
    app.world.despawn(gone);

    app.update();

    assert_eq!(physics(&mut app).linear_velocity(stripped), None);
    assert_eq!(physics(&mut app).linear_velocity(gone), None);
    assert_eq!(physics(&mut app).linear_velocity(kept), Some(Vector3::UNIT_X));
}

#[test]
fn a_body_put_to_sleep_before_it_is_built_sleeps_through_its_first_step() {
    let mut app = ticking_app();
    let sleeper = spawn_body(&mut app, Vector3::new(0.0, 10.0, 0.0));
    let woken = spawn_body(&mut app, Vector3::new(5.0, 10.0, 0.0));
    for entity in [sleeper, woken] {
        app.world.add_component(entity, Rigidbody3D::default());
        assert_eq!(physics(&mut app).is_sleeping(entity), None);
        physics(&mut app).sleep(entity);
        assert_eq!(physics(&mut app).is_sleeping(entity), Some(true));
    }
    physics(&mut app).wake_up(woken);
    assert_eq!(physics(&mut app).is_sleeping(woken), Some(false));

    app.update();

    assert_eq!(physics(&mut app).is_sleeping(sleeper), Some(true));
    assert_eq!(position(&app, sleeper).y, 10.0);
    assert_eq!(physics(&mut app).is_sleeping(woken), Some(false));
    assert!(position(&app, woken).y < 10.0, "gravity pulls the woken body");
}

#[test]
fn a_kinematic_move_asked_before_the_body_is_built_runs_on_its_first_step() {
    let mut app = ticking_app();
    let entity = spawn_body(&mut app, Vector3::ZERO);
    app.world
        .add_component(entity, Rigidbody3D::default().with_body_type(BodyType::Kinematic));
    let turn = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, std::f32::consts::FRAC_PI_2);
    physics(&mut app).move_position(entity, Vector3::new(1.0, 2.0, 3.0));
    physics(&mut app).move_rotation(entity, turn);

    app.update();

    let transform = app.world.get_component::<WorldTransform3D>(entity).unwrap();
    assert_eq!(transform.position(), Vector3::new(1.0, 2.0, 3.0));
    assert!(transform.rotation().to_glam().abs_diff_eq(turn.to_glam(), 1e-5));
}
