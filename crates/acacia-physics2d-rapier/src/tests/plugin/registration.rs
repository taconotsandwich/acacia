#[test]
fn plugin_registers_resources() {
    let app = make_app();
    assert!(app.world.get_resource::<PhysicsWorlds2D>().is_some());
    assert!(app.world.get_resource::<PhysicsConfig2D>().is_some());
    assert!(app.world.get_resource::<ForceBuffer2D>().is_some());
    assert!(app.world.get_resource::<PhysicsSyncScratch2D>().is_some());
    assert!(app
        .world
        .get_resource::<PhysicsWritebackScratch2D>()
        .is_some());
    let worlds = app.world.resource::<PhysicsWorlds2D>();
    assert!(worlds.contains(WorldId2D(0)));
}

#[test]
fn plugin_without_node_preserves_registration_for_later_node_plugin() {
    let mut app = App::new();
    app.add_plugin(PhysicsPlugin2D);
    app.add_plugin(NodePlugin);
    assert!(app.world.get_resource::<PhysicsWorlds2D>().is_some());
}

#[test]
fn plugin_node_components_save_and_load_with_stable_fields() {
    use acacia_node::{load_node, save_node, to_toml_string, NodeComponentRegistry};
    use uuid::Uuid;

    let mut app = make_app();
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::D2);
    app.world
        .add_component(entity, LocalTransform2D::identity());
    app.world.add_component(
        entity,
        Rigidbody2D {
            body_type: BodyType2D::Kinematic,
            gravity_scale: 0.5,
            linear_damping: 0.1,
            angular_damping: 0.2,
            freeze_rotation: true,
            freeze_position: BVec2::new(false, true),
            ccd_enabled: true,
            mass_override: Some(12.0),
            world: WorldId2D(7),
            interpolation: Interpolation2D::Interpolate,
        },
    );
    app.world.add_component(entity, Collider2D::circle(0.5));
    app.world.add_component(
        entity,
        acacia_physics2d::components::ColliderProps2D {
            filter: acacia_ecs::CollisionFilter::default(),
            offset: Vec2::new(1.0, 2.0),
            is_trigger: true,
            material: acacia_physics2d::components::PhysicsMaterial2D::default(),
            density: 2.5,
            contact_skin: 0.01,
        },
    );
    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let node_file = save_node(
        &app.world,
        &registry,
        Uuid::new_v4(),
        "Physics2DNode",
        &[entity],
    )
    .expect("physics2d components should save");
    let toml = to_toml_string(&node_file).expect("node file should serialize");

    let mut loaded_app = make_app();
    let loaded_registry = loaded_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml)
        .expect("physics2d components should load");
    let loaded = load.root_entities[0];

    let body = loaded_app
        .world
        .get_component::<Rigidbody2D>(loaded)
        .expect("rigidbody2d should load");
    assert_eq!(body.body_type, BodyType2D::Kinematic);
    assert_eq!(body.gravity_scale, 0.5);
    assert_eq!(body.linear_damping, 0.1);
    assert_eq!(body.angular_damping, 0.2);
    assert!(body.freeze_rotation);
    assert_eq!(body.freeze_position, BVec2::new(false, true));
    assert!(body.ccd_enabled);
    assert_eq!(body.mass_override, Some(12.0));
    assert_eq!(body.world, WorldId2D(7));
    assert_eq!(body.interpolation, Interpolation2D::Interpolate);

    let col = loaded_app
        .world
        .get_component::<Collider2D>(loaded)
        .expect("collider2d should load");
    assert_eq!(*col, Collider2D::circle(0.5));

    let props = loaded_app
        .world
        .get_component::<acacia_physics2d::components::ColliderProps2D>(loaded)
        .expect("collider props should load");
    assert_eq!(props.offset, Vec2::new(1.0, 2.0));
    assert!(props.is_trigger);
    assert_eq!(props.density, 2.5);
    assert_eq!(props.contact_skin, 0.01);
}
