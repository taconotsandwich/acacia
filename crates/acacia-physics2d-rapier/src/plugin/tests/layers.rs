#[test]
fn layers2d_node_round_trip() {
    use acacia_node::{load_node, save_node, to_toml_string, NodeComponentRegistry};
    use uuid::Uuid;

    let mut app = make_app();
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::D2);
    app.world
        .add_component(entity, LocalTransform2D::identity());
    app.world.add_component(entity, Layers2D::from_bits(6));

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let node_file = save_node(
        &app.world,
        &registry,
        Uuid::new_v4(),
        "LayersNode",
        &[entity],
    )
    .expect("save");
    let toml = to_toml_string(&node_file).expect("serialize");

    let mut loaded_app = make_app();
    let loaded_registry = loaded_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("load");
    let loaded = load.root_entities[0];
    let layers = loaded_app
        .world
        .get_component::<Layers2D>(loaded)
        .expect("Layers2D should be on loaded entity");
    assert_eq!(layers.bits, 6);
}

// -------------------------------------------------------------------
// Collision-matrix wiring (authored matrix -> runtime filtering)
// -------------------------------------------------------------------

/// Spawn a dynamic body with a circle collider on `layer`, near the origin.
/// Two such bodies on top of each other contact unless their layer pair is
/// disabled in the matrix.
fn spawn_layered_body_2d(app: &mut App, pos: Vec2, layer: u8) -> Entity {
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D {
            gravity_scale: 0.0,
            ..Default::default()
        },
    );
    app.world.insert(e, Collider2D::circle(0.5));
    app.world.insert(e, Layers2D::single(layer));
    app.world.insert(e, local(pos));
    app.world.insert(e, global(pos));
    e
}

fn pair_in_collision_events_2d(app: &App, a: Entity, b: Entity) -> bool {
    collision_events(app)
        .iter()
        .any(|ev| (ev.entity_a == a && ev.entity_b == b) || (ev.entity_a == b && ev.entity_b == a))
}

#[test]
fn apply_collision_matrix_2d_system_copies_bridge_into_runtime_matrix() {
    use acacia_ecs::tags::CollisionMatrices;
    let mut app = make_app();
    let mut bridge = CollisionMatrices::default();
    bridge.matrix_2d[1] = !(1 << 2);
    bridge.matrix_2d[2] = !(1 << 1);
    app.world.insert_resource(bridge);

    app.update();

    let matrix = app.world.resource::<CollisionMatrix2D>();
    assert!(!matrix.can_collide(1, 2), "(1,2) must be disabled");
    assert!(matrix.can_collide(0, 3), "untouched pairs still collide");
}

#[test]
fn disabled_layer_pair_produces_no_contact_2d() {
    use acacia_ecs::tags::CollisionMatrices;
    let mut app = make_app();
    let mut bridge = CollisionMatrices::default();
    bridge.matrix_2d[1] = !(1 << 2);
    bridge.matrix_2d[2] = !(1 << 1);
    app.world.insert_resource(bridge);

    let a = spawn_layered_body_2d(&mut app, Vec2::ZERO, 1);
    let b = spawn_layered_body_2d(&mut app, Vec2::new(0.1, 0.0), 2);

    let mut contacted = false;
    for _ in 0..30 {
        app.update();
        if pair_in_collision_events_2d(&app, a, b) {
            contacted = true;
        }
    }
    assert!(
        !contacted,
        "2D bodies on a disabled layer pair must not register contact"
    );
}

#[test]
fn enabled_layer_pair_produces_contact_2d() {
    use acacia_ecs::tags::CollisionMatrices;
    let mut app = make_app();
    app.world.insert_resource(CollisionMatrices::default());

    let a = spawn_layered_body_2d(&mut app, Vec2::ZERO, 1);
    let b = spawn_layered_body_2d(&mut app, Vec2::new(0.1, 0.0), 2);

    let mut contacted = false;
    for _ in 0..30 {
        app.update();
        if pair_in_collision_events_2d(&app, a, b) {
            contacted = true;
            break;
        }
    }
    assert!(
        contacted,
        "2D bodies on an enabled layer pair must register contact"
    );
}

#[test]
fn absent_bridge_keeps_default_all_collide_2d() {
    // No CollisionMatrices resource -> runtime matrix stays all-collide.
    let mut app = make_app();
    let a = spawn_layered_body_2d(&mut app, Vec2::ZERO, 1);
    let b = spawn_layered_body_2d(&mut app, Vec2::new(0.1, 0.0), 2);

    let mut contacted = false;
    for _ in 0..30 {
        app.update();
        if pair_in_collision_events_2d(&app, a, b) {
            contacted = true;
            break;
        }
    }
    assert!(
        contacted,
        "with no authored matrix, 2D layers must collide as before"
    );
}

#[test]
fn exclusive_simulate_applies_authored_matrix_2d() {
    use acacia_ecs::tags::CollisionMatrices;
    use acacia_physics2d::resources::SimulationMode2D;

    let mut app = make_app();
    app.world.resource_mut::<PhysicsConfig2D>().simulation_mode = SimulationMode2D::Script;
    let mut bridge = CollisionMatrices::default();
    bridge.matrix_2d[1] = !(1 << 2);
    bridge.matrix_2d[2] = !(1 << 1);
    app.world.insert_resource(bridge);

    spawn_layered_body_2d(&mut app, Vec2::ZERO, 1);
    spawn_layered_body_2d(&mut app, Vec2::new(0.1, 0.0), 2);

    // The exclusive simulate path must pull the bridge into the runtime
    // matrix before building colliders.
    app.physics2d_simulate(0.016);

    let matrix = app.world.resource::<CollisionMatrix2D>();
    assert!(
        !matrix.can_collide(1, 2),
        "exclusive path must apply the authored matrix"
    );
}

// Silence unused-import warnings for the trait-imported-for-tests pattern.
#[allow(dead_code)]
fn _ext_compile_check(app: &mut App, _: PhysicsHit2D, _: OverlapHit2D) {
    let _ = app.physics2d_raycast(
        WorldId2D(0),
        Vec2::ZERO,
        Vec2::X,
        1.0,
        PhysicsQuery2D::default(),
    );
}
