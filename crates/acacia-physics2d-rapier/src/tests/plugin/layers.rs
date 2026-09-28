#[test]
fn collider_filter_node_round_trip() {
    use acacia_node::{load_node, save_node, to_toml_string, NodeComponentRegistry};
    use uuid::Uuid;

    let mut app = make_app();
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::D2);
    app.world
        .add_component(entity, LocalTransform2D::identity());
    set_filter_2d(&mut app, entity, 6, 9);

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
        .get_component::<ColliderProps2D>(loaded)
        .expect("ColliderProps2D should be on loaded entity");
    assert_eq!(
        layers.filter,
        acacia_ecs::CollisionFilter {
            membership: 6,
            mask: 9
        }
    );
}

fn set_filter_2d(app: &mut App, entity: acacia_core::Entity, membership: u32, mask: u32) {
    let mut props = app
        .world
        .get_component::<ColliderProps2D>(entity)
        .map(|props| props.clone())
        .unwrap_or_default();
    props.filter = acacia_ecs::CollisionFilter { membership, mask };
    app.world.insert(entity, props);
}
fn spawn_filtered_body_2d(
    app: &mut App,
    pos: Vec2,
    membership: u32,
    mask: u32,
) -> acacia_core::Entity {
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D {
            gravity_scale: 0.0,
            ..Default::default()
        },
    );
    app.world.insert(e, Collider2D::circle(0.5));
    set_filter_2d(app, e, membership, mask);
    app.world.insert(e, local(pos));
    app.world.insert(e, global(pos));
    e
}
fn pair_in_contact_2d(app: &App, a: acacia_core::Entity, b: acacia_core::Entity) -> bool {
    collision_events(app)
        .iter()
        .any(|ev| (ev.entity_a == a && ev.entity_b == b) || (ev.entity_a == b && ev.entity_b == a))
}

#[test]
fn collision_requires_both_masks_and_updates_at_runtime() {
    let mut app = make_app();
    let a = spawn_filtered_body_2d(&mut app, Vec2::ZERO, 2, 4);
    let b = spawn_filtered_body_2d(&mut app, Vec2::new(0.1, 0.0), 4, 0);
    for _ in 0..5 {
        app.update();
        assert!(!pair_in_contact_2d(&app, a, b));
    }
    set_filter_2d(&mut app, b, 4, 2);
    let mut contacted = false;
    for _ in 0..10 {
        app.update();
        contacted |= pair_in_contact_2d(&app, a, b);
    }
    assert!(
        contacted,
        "editing a live collider filter must enable its permitted pair"
    );
}
#[test]
fn zero_membership_never_contacts() {
    let mut app = make_app();
    let a = spawn_filtered_body_2d(&mut app, Vec2::ZERO, 0, u32::MAX);
    let b = spawn_filtered_body_2d(&mut app, Vec2::new(0.1, 0.0), 4, u32::MAX);
    for _ in 0..10 {
        app.update();
        assert!(!pair_in_contact_2d(&app, a, b));
    }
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

#[test]
fn exclusive_simulate_uses_collider_filters() {
    let mut app = make_app();
    app.world.resource_mut::<PhysicsConfig2D>().simulation_mode =
        acacia_physics2d::SimulationMode2D::Script;
    let a = spawn_filtered_body_2d(&mut app, Vec2::ZERO, 2, 4);
    let b = spawn_filtered_body_2d(&mut app, Vec2::new(0.1, 0.0), 4, 0);
    for _ in 0..10 {
        app.physics2d_simulate(0.016);
        assert!(!pair_in_contact_2d(&app, a, b));
    }
}
