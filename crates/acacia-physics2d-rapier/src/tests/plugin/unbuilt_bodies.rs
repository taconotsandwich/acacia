// -------------------------------------------------------------------
// Velocities set before the body is built
// -------------------------------------------------------------------

/// A body that nothing slows down: no gravity, no damping and no collider.
fn spawn_free(app: &mut App, position: Vector2) -> Entity {
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        Rigidbody2D::default().with_gravity_scale(0.0).unwrap().with_angular_damping(0.0).unwrap(),
    );
    app.world.insert(entity, local(position));
    app.world.insert(entity, global(position));
    entity
}

/// The linear and angular velocity `entity` has in the 2D world `id`.
fn velocity_in(app: &App, id: u32, entity: Entity) -> (Option<Vector2>, Option<f32>) {
    app.world
        .resource::<PhysicsWorlds2D>()
        .get(WorldId2D(id))
        .map_or((None, None), |world| {
            (world.linear_velocity(entity), world.angular_velocity(entity))
        })
}

fn set_velocity_in(app: &mut App, id: u32, entity: Entity, linear: Vector2, angular: f32) {
    let mut physics_worlds2_d = app.world.resource_mut::<PhysicsWorlds2D>();
    let world = physics_worlds2_d.get_or_default(WorldId2D(id));
    world.set_linear_velocity(entity, linear);
    world.set_angular_velocity(entity, angular);
}

fn has_body_in(app: &App, id: u32, entity: Entity) -> bool {
    app.world
        .resource::<PhysicsWorlds2D>()
        .get(WorldId2D(id))
        .is_some_and(|world| world.has_body(entity))
}

#[test]
fn a_velocity_set_before_the_body_is_built_moves_it_from_the_first_step() {
    let mut app = ticking_app();
    let entity = spawn_free(&mut app, Vector2::ZERO);
    assert_eq!(velocity_in(&app, 0, entity), (None, None));
    set_velocity_in(&mut app, 0, entity, Vector2::UNIT_X, 1.0);
    assert_eq!(velocity_in(&app, 0, entity), (Some(Vector2::UNIT_X), Some(1.0)));

    app.update();

    assert!(has_body_in(&app, 0, entity));
    assert_eq!(velocity_in(&app, 0, entity), (Some(Vector2::UNIT_X), Some(1.0)));
    assert!(body_pos(&app, entity).x > 0.0);
}

#[test]
fn a_velocity_set_before_a_script_driven_step_starts_the_body() {
    let mut app = make_app();
    app.world.resource_mut::<PhysicsSettings2D>().simulation_mode = SimulationMode::Script;
    let entity = spawn_free(&mut app, Vector2::ZERO);
    let gone = spawn_free(&mut app, Vector2::new(5.0, 0.0));
    set_velocity_in(&mut app, 0, entity, Vector2::UNIT_X, 1.0);
    set_velocity_in(&mut app, 0, gone, Vector2::UNIT_X, 1.0);
    app.world.despawn(gone);

    app.physics_2d_simulate(0.016);

    assert!(has_body_in(&app, 0, entity));
    assert_eq!(velocity_in(&app, 0, entity), (Some(Vector2::UNIT_X), Some(1.0)));
    assert!(body_pos(&app, entity).x > 0.0);
    assert_eq!(velocity_in(&app, 0, gone), (None, None));
}

#[test]
fn a_kept_velocity_is_applied_once() {
    let mut app = ticking_app();
    let entity = spawn_free(&mut app, Vector2::ZERO);
    set_velocity_in(&mut app, 0, entity, Vector2::UNIT_X, 1.0);
    app.update();

    app.world.set_component_enabled::<Rigidbody2D>(entity, false);
    app.update();
    assert!(!has_body_in(&app, 0, entity));
    app.world.set_component_enabled::<Rigidbody2D>(entity, true);
    app.update();

    assert_eq!(velocity_in(&app, 0, entity), (Some(Vector2::ZERO), Some(0.0)));
}

#[test]
fn a_velocity_set_on_a_disabled_body_waits_until_it_is_enabled() {
    let mut app = ticking_app();
    let bare = spawn_free(&mut app, Vector2::ZERO);
    let solid = spawn_free(&mut app, Vector2::new(5.0, 0.0));
    app.world.insert(solid, circle(0.5));
    for entity in [bare, solid] {
        app.world.set_component_enabled::<Rigidbody2D>(entity, false);
        set_velocity_in(&mut app, 0, entity, Vector2::UNIT_X, 1.0);
    }
    app.update();
    assert!(!has_body_in(&app, 0, bare));
    assert!(has_body_in(&app, 0, solid), "its collider stands as a static body");
    for entity in [bare, solid] {
        assert_eq!(velocity_in(&app, 0, entity), (Some(Vector2::UNIT_X), Some(1.0)));
        set_velocity_in(&mut app, 0, entity, Vector2::UNIT_Y, 2.0);
    }
    app.update();
    for entity in [bare, solid] {
        assert_eq!(velocity_in(&app, 0, entity), (Some(Vector2::UNIT_Y), Some(2.0)));
        app.world.set_component_enabled::<Rigidbody2D>(entity, true);
    }
    assert_eq!(body_pos(&app, solid), Vector2::new(5.0, 0.0));

    app.update();

    for (entity, start) in [(bare, Vector2::ZERO), (solid, Vector2::new(5.0, 0.0))] {
        assert_eq!(velocity_in(&app, 0, entity), (Some(Vector2::UNIT_Y), Some(2.0)));
        assert!(body_pos(&app, entity).y > start.y);
    }
}

#[test]
fn a_kept_velocity_goes_with_the_rigidbody_or_its_entity() {
    let mut app = ticking_app();
    let stripped = spawn_free(&mut app, Vector2::ZERO);
    let gone = spawn_free(&mut app, Vector2::new(5.0, 0.0));
    let kept = spawn_free(&mut app, Vector2::new(10.0, 0.0));
    for entity in [stripped, gone, kept] {
        app.world.set_component_enabled::<Rigidbody2D>(entity, false);
        set_velocity_in(&mut app, 0, entity, Vector2::UNIT_X, 1.0);
    }
    app.world.remove_component::<Rigidbody2D>(stripped);
    app.world.despawn(gone);

    app.update();

    assert_eq!(velocity_in(&app, 0, stripped), (None, None));
    assert_eq!(velocity_in(&app, 0, gone), (None, None));
    assert_eq!(velocity_in(&app, 0, kept), (Some(Vector2::UNIT_X), Some(1.0)));
}

#[test]
fn a_kept_velocity_follows_the_rigidbody_to_the_world_it_is_built_in() {
    let mut app = ticking_app();
    let moved = spawn_free(&mut app, Vector2::ZERO);
    let overridden = spawn_free(&mut app, Vector2::new(5.0, 0.0));
    for entity in [moved, overridden] {
        set_velocity_in(&mut app, 0, entity, Vector2::UNIT_X, 1.0);
        app.world
            .get_component_mut::<Rigidbody2D>(entity)
            .unwrap()
            .set_world_id(1);
    }
    app.world
        .resource_mut::<PhysicsWorlds2D>()
        .get_or_default(WorldId2D(1))
        .set_linear_velocity(overridden, Vector2::UNIT_Y);

    app.update();

    for entity in [moved, overridden] {
        assert!(has_body_in(&app, 1, entity));
        assert_eq!(velocity_in(&app, 0, entity), (None, None));
    }
    assert_eq!(velocity_in(&app, 1, moved), (Some(Vector2::UNIT_X), Some(1.0)));
    assert_eq!(
        velocity_in(&app, 1, overridden),
        (Some(Vector2::UNIT_Y), Some(1.0)),
        "a velocity set in the body's own world wins"
    );
}
