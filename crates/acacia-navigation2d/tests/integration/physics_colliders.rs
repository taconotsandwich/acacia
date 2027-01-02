use acacia_app::App;
use acacia_core::engine::{ToGlam, ToScript, script_slice};
use acacia_core::{BodyType, Entity, Vector2};
use acacia_ecs::{Children, CollisionFilter, FixedTimestep, Parent, WorldTransform2D};
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::area::NavAreaId;
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation2d::{
    NavMeshBakeSettings2D, NavMeshBuilder2D, NavMeshSurface2D, NavigationPlugin2D, NavigationSettings2D,
    NavigationWorld2D, engine,
};
use acacia_physics2d::{Collider2D, ColliderShape2D, Rigidbody2D};
use glam::Vec2;

fn room() -> Vec<Vec2> {
    vec![
        Vec2::splat(-20.0),
        Vec2::new(20.0, -20.0),
        Vec2::splat(20.0),
        Vec2::new(-20.0, 20.0),
    ]
}

fn app() -> App {
    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(FixedTimestep::default());
    app.add_plugin(NavigationPlugin2D);
    app.world.register_component::<Collider2D>("Collider2D");
    app.world.register_component::<Rigidbody2D>("Rigidbody2D");
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![AgentType {
        radius: 0.0,
        ..Default::default()
    }];
    app
}

fn surface(app: &mut App) -> Entity {
    let entity = app.world.spawn();
    app.world
        .add_component(entity, NavMeshSurface2D::default().with_outline(room().to_script()));
    entity
}

fn collider(app: &mut App, shape: ColliderShape2D, position: Vec2) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(entity, Collider2D::default().with_shape(shape));
    app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(position.to_script())
            .to_world(),
    );
    entity
}

fn contains(app: &App, point: Vec2) -> bool {
    engine::query(&app.world.resource::<NavigationWorld2D>(), NavAgentTypeId(0))
        .unwrap()
        .nav_mesh()
        .locate(point)
        .is_some()
}

fn bake(app: &mut App) {
    engine::bake_scene(&mut app.world, NavAgentTypeId(0)).unwrap();
}

#[test]
fn closed_shapes_keep_their_outlines_offsets_and_world_transforms() {
    let cases = [
        (
            ColliderShape2D::Circle { radius: 1.0 },
            Vec2::new(0.7, 0.0),
            Vec2::new(0.9, 0.9),
        ),
        (
            ColliderShape2D::Box {
                half_extents: Vector2::new(2.0, 0.5),
            },
            Vec2::new(1.8, 0.3),
            Vec2::new(0.0, 0.8),
        ),
        (
            ColliderShape2D::Capsule {
                half_height: 2.0,
                radius: 0.5,
            },
            Vec2::new(0.3, 2.3),
            Vec2::new(0.45, 2.45),
        ),
        (
            ColliderShape2D::Capsule {
                half_height: 0.0,
                radius: 1.0,
            },
            Vec2::new(0.7, 0.0),
            Vec2::new(0.9, 0.9),
        ),
        (
            ColliderShape2D::Polygon {
                vertices: vec![
                    Vector2::new(-1.0, -1.0),
                    Vector2::new(1.0, -1.0),
                    Vector2::new(1.0, 0.0),
                    Vector2::ZERO,
                    Vector2::new(0.0, 1.0),
                    Vector2::new(-1.0, 1.0),
                ],
            },
            Vec2::new(-0.5, 0.5),
            Vec2::splat(0.5),
        ),
    ];
    for (shape, inside, outside) in cases {
        let mut app = app();
        surface(&mut app);
        let entity = collider(&mut app, shape, Vec2::ZERO);
        let transform = acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(3.0, 4.0))
            .with_local_rotation(std::f32::consts::FRAC_PI_2)
            .with_local_scale(Vector2::new(-2.0, 1.5))
            .to_world();
        app.world.add_component(entity, transform);
        let offset = Vec2::new(0.75, -0.5);
        app.world
            .get_component_mut::<Collider2D>(entity)
            .unwrap()
            .set_offset(offset.to_script());
        bake(&mut app);
        assert!(!contains(
            &app,
            transform.to_matrix().to_glam().transform_point2(inside + offset)
        ));
        assert!(contains(
            &app,
            transform.to_matrix().to_glam().transform_point2(outside + offset)
        ));
        assert!(contains(&app, Vec2::ZERO));
    }
}

#[test]
fn edge_colliders_are_open_barriers_grown_by_the_agent_radius() {
    let mut app = app();
    surface(&mut app);
    app.world.resource_mut::<NavigationSettings>().agent_types[0].radius = 0.25;
    let entity = collider(
        &mut app,
        ColliderShape2D::Edge {
            points: vec![Vector2::new(-2.0, 0.0), Vector2::ZERO, Vector2::new(0.0, 2.0)],
        },
        Vec2::new(3.0, 4.0),
    );
    app.world
        .get_component_mut::<Collider2D>(entity)
        .unwrap()
        .set_offset(Vector2::new(0.0, 1.0));
    bake(&mut app);
    assert!(!contains(&app, Vec2::new(2.0, 5.1)));
    assert!(!contains(&app, Vec2::new(3.1, 6.0)));
    assert!(contains(&app, Vec2::new(2.0, 6.0)));
    let hit = app
        .world
        .resource::<NavigationWorld2D>()
        .raycast(Vector2::new(2.0, 4.0), Vector2::new(2.0, 6.0), NavAgentTypeId(0))
        .expect("the ray leaves the navmesh at the collider");
    assert!(hit.position.y < 5.0);
}

#[test]
fn nearest_body_activity_layers_and_triggers_control_collection() {
    let mut app = app();
    surface(&mut app);
    let root = app.world.spawn();
    app.world
        .add_component(root, Rigidbody2D::default().with_body_type(BodyType::Static));
    let middle = app.world.spawn();
    app.world.set_parent(middle, root);
    let entity = collider(&mut app, ColliderShape2D::Circle { radius: 1.0 }, Vec2::ZERO);
    app.world.set_parent(entity, middle);
    app.world
        .get_component_mut::<Collider2D>(entity)
        .unwrap()
        .set_filter(CollisionFilter { membership: 2, mask: 0 });
    app.world.resource_mut::<NavigationSettings2D>().obstacle_layers = 2;
    bake(&mut app);
    assert!(!contains(&app, Vec2::ZERO));
    for body_type in [BodyType::Dynamic, BodyType::Kinematic] {
        app.world
            .add_component(middle, Rigidbody2D::default().with_body_type(body_type));
        bake(&mut app);
        assert!(contains(&app, Vec2::ZERO));
    }
    app.world
        .add_component(middle, Rigidbody2D::default().with_body_type(BodyType::Static));
    app.world.set_component_enabled::<Rigidbody2D>(middle, false);
    bake(&mut app);
    assert!(contains(&app, Vec2::ZERO));
    app.world.remove_component::<Rigidbody2D>(middle);
    app.world.resource_mut::<NavigationSettings2D>().obstacle_layers = 1;
    bake(&mut app);
    assert!(contains(&app, Vec2::ZERO));
    app.world.resource_mut::<NavigationSettings2D>().obstacle_layers = 2;
    app.world
        .get_component_mut::<Collider2D>(entity)
        .unwrap()
        .set_is_trigger(true);
    bake(&mut app);
    assert!(contains(&app, Vec2::ZERO));
    app.world
        .get_component_mut::<Collider2D>(entity)
        .unwrap()
        .set_is_trigger(false);
    app.world.set_component_enabled::<Collider2D>(entity, false);
    bake(&mut app);
    assert!(contains(&app, Vec2::ZERO));
    app.world.set_component_enabled::<Collider2D>(entity, true);
    bake(&mut app);
    assert!(!contains(&app, Vec2::ZERO));
    app.world.set_active(root, false);
    app.world.propagate_active_hierarchy();
    bake(&mut app);
    assert!(contains(&app, Vec2::ZERO));
    app.world.set_active(root, true);
    app.world.propagate_active_hierarchy();
    bake(&mut app);
    assert!(!contains(&app, Vec2::ZERO));
}

#[test]
fn rooted_sources_exclude_outside_colliders_and_direct_collection_uses_its_mask() {
    let mut app = app();
    let root = surface(&mut app);
    let entity = collider(&mut app, ColliderShape2D::Circle { radius: 1.0 }, Vec2::ZERO);
    app.world.set_parent(entity, root);
    collider(&mut app, ColliderShape2D::Circle { radius: 1.0 }, Vec2::new(8.0, 0.0));
    let mut builder = NavMeshBuilder2D::new();
    engine::builder_add_sources(&mut builder, &app.world, root);
    let agent = AgentType {
        radius: 0.0,
        ..Default::default()
    };
    let mesh = engine::builder_bake(&builder, &agent, &NavMeshBakeSettings2D::default()).unwrap();
    assert!(mesh.locate(Vec2::ZERO).is_none());
    assert!(mesh.locate(Vec2::new(8.0, 0.0)).is_some());
    for mask in [0, 1] {
        builder.clear();
        builder.add_outline(script_slice(&room()), NavAreaId(0));
        acacia_navigation2d::physics::collect_collider_obstacles(&app.world, mask, &mut builder);
        let mesh = engine::builder_bake(&builder, &agent, &NavMeshBakeSettings2D::default()).unwrap();
        assert_eq!(mesh.locate(Vec2::ZERO).is_none(), mask == 1);
        assert_eq!(mesh.locate(Vec2::new(8.0, 0.0)).is_none(), mask == 1);
    }
}

fn tick(app: &mut App) {
    let mut timestep = app.world.resource_mut::<FixedTimestep>();
    timestep.accumulator = 1.0 / 60.0;
    timestep.delta_secs = 1.0 / 60.0;
    app.update();
}

#[test]
fn auto_bake_tracks_collider_changes_and_removal() {
    let mut app = app();
    surface(&mut app);
    let entity = collider(&mut app, ColliderShape2D::Circle { radius: 1.0 }, Vec2::ZERO);
    tick(&mut app);
    assert!(!contains(&app, Vec2::ZERO));
    let generation = app
        .world
        .resource::<NavigationWorld2D>()
        .nav_mesh_generation(NavAgentTypeId(0));
    tick(&mut app);
    assert_eq!(
        app.world
            .resource::<NavigationWorld2D>()
            .nav_mesh_generation(NavAgentTypeId(0)),
        generation
    );
    let mut wt = app.world.get_component_mut::<WorldTransform2D>(entity).unwrap();
    *wt = acacia_ecs::engine::world_transform_2d(
        wt.position().to_glam().with_x(8.0),
        wt.rotation(),
        wt.scale().to_glam(),
    );
    tick(&mut app);
    assert!(contains(&app, Vec2::ZERO));
    assert!(!contains(&app, Vec2::new(8.0, 0.0)));
    app.world.add_component(
        entity,
        Collider2D::default().with_shape(ColliderShape2D::Box {
            half_extents: Vector2::splat(2.0),
        }),
    );
    tick(&mut app);
    assert!(!contains(&app, Vec2::new(9.5, 0.0)));
    app.world.resource_mut::<NavigationSettings2D>().obstacle_layers = 0;
    tick(&mut app);
    assert!(contains(&app, Vec2::new(8.0, 0.0)));
    app.world.resource_mut::<NavigationSettings2D>().obstacle_layers = u32::MAX;
    tick(&mut app);
    assert!(!contains(&app, Vec2::new(8.0, 0.0)));
    app.world.despawn(entity);
    tick(&mut app);
    assert!(contains(&app, Vec2::new(8.0, 0.0)));
}
