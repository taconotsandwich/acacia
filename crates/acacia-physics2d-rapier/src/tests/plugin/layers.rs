#[test]
fn collider_filter_node_round_trip() {
    use acacia_node::{NodeComponentRegistry, load_node, save_node, to_toml_string};
    use uuid::Uuid;

    let mut app = make_app();
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::D2);
    app.world.add_component(entity, Transform2D::identity());
    set_filter_2d(&mut app, entity, 6, 9);

    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let node_file = save_node(&app.world, &registry, Uuid::new_v4(), "LayersNode", &[entity]).expect("save");
    let toml = to_toml_string(&node_file).expect("serialize");

    let mut loaded_app = make_app();
    let loaded_registry = loaded_app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("load");
    let loaded = load.root_entities[0];
    let layers = loaded_app
        .world
        .get_component::<Collider2D>(loaded)
        .expect("Collider2D should be on loaded entity");
    assert_eq!(layers.filter(), acacia_ecs::CollisionFilter { membership: 6, mask: 9 });
}

fn set_filter_2d(app: &mut App, entity: acacia_core::Entity, membership: u32, mask: u32) {
    let collider = app
        .world
        .get_component::<Collider2D>(entity)
        .map(|collider| collider.clone())
        .unwrap_or_default();
    app.world.insert(
        entity,
        collider.with_filter(acacia_ecs::CollisionFilter { membership, mask }),
    );
}
fn spawn_filtered_body_2d(app: &mut App, pos: Vector2, membership: u32, mask: u32) -> acacia_core::Entity {
    let e = app.world.spawn();
    app.world.insert(e, Rigidbody2D::default().with_gravity_scale(0.0));
    app.world.insert(e, circle(0.5));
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
    let a = spawn_filtered_body_2d(&mut app, Vector2::ZERO, 2, 4);
    let b = spawn_filtered_body_2d(&mut app, Vector2::new(0.1, 0.0), 4, 0);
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
    let a = spawn_filtered_body_2d(&mut app, Vector2::ZERO, 0, u32::MAX);
    let b = spawn_filtered_body_2d(&mut app, Vector2::new(0.1, 0.0), 4, u32::MAX);
    for _ in 0..10 {
        app.update();
        assert!(!pair_in_contact_2d(&app, a, b));
    }
}
/// The membership and mask bits of the collider the backend of world 0
/// holds for `entity`.
fn backend_filter_2d(app: &App, entity: Entity) -> (u32, u32) {
    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let groups = worlds
        .get(WorldId2D(0))
        .expect("world 0 exists from the start")
        .backend_as_any()
        .downcast_ref::<RapierBackend2D>()
        .expect("the plugin installs the Rapier backend")
        .collider(entity)
        .expect("the entity has a collider")
        .collision_groups();
    (groups.memberships.bits(), groups.filter.bits())
}

#[test]
fn a_rebuilt_collider_carries_its_filter_from_the_step_that_rebuilt_it() {
    let mut app = make_app();
    app.add_resource(FixedTimestep {
        fixed_delta_secs: DEFAULT_FIXED_DELTA_SECS,
        delta_secs: DEFAULT_FIXED_DELTA_SECS,
        max_iterations: 1,
        ..FixedTimestep::new()
    });
    let body = spawn_filtered_body_2d(&mut app, Vector2::ZERO, 2, 4);
    let bare_collider = app.world.spawn();
    app.world.insert(bare_collider, circle(0.5));
    set_filter_2d(&mut app, bare_collider, 2, 4);
    app.world.insert(bare_collider, local(Vector2::UNIT_X * 5.0));
    app.world.insert(bare_collider, global(Vector2::UNIT_X * 5.0));
    app.update();
    for entity in [body, bare_collider] {
        assert_eq!(backend_filter_2d(&app, entity), (2, 4));
    }

    for entity in [body, bare_collider] {
        set_filter_2d(&mut app, entity, 8, 16);
    }
    app.update();

    for entity in [body, bare_collider] {
        assert_eq!(
            backend_filter_2d(&app, entity),
            (8, 16),
            "one step after the filter changed, the rebuilt collider must carry it"
        );
    }
}

#[test]
fn exclusive_simulate_uses_collider_filters() {
    let mut app = make_app();
    app.world.resource_mut::<PhysicsSettings2D>().simulation_mode = acacia_physics2d::SimulationMode2D::Script;
    let a = spawn_filtered_body_2d(&mut app, Vector2::ZERO, 2, 4);
    let b = spawn_filtered_body_2d(&mut app, Vector2::new(0.1, 0.0), 4, 0);
    for _ in 0..10 {
        app.physics_2d_simulate(0.016);
        assert!(!pair_in_contact_2d(&app, a, b));
    }
}
