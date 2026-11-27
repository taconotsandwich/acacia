use acacia_app::{App, Time};
use acacia_core::Entity;
use acacia_ecs::{Children, CollisionFilter, FixedTimestep, GlobalTransform2D, Parent};
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::config::NavigationConfig;
use acacia_navigation2d::{
    NavMeshBakeSettings2D, NavMeshBuilder2D, NavMeshSurface2D, NavigationConfig2D,
    NavigationPlugin2D, NavigationWorld2D,
};
use acacia_physics2d::{BodyType2D, Collider2D, ColliderProps2D, Rigidbody2D};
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
    app.add_resource(Time::new());
    app.add_resource(FixedTimestep::default());
    app.add_plugin(NavigationPlugin2D);
    app.world.register_component::<Collider2D>("Collider2D");
    app.world
        .register_component::<ColliderProps2D>("ColliderProps2D");
    app.world.register_component::<Rigidbody2D>("Rigidbody2D");
    app.world
        .register_component::<GlobalTransform2D>("GlobalTransform2D");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");
    app.world.resource_mut::<NavigationConfig>().agent_types = vec![AgentType {
        radius: 0.0,
        ..Default::default()
    }];
    app
}

fn surface(app: &mut App) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        NavMeshSurface2D {
            outline: room(),
            ..Default::default()
        },
    );
    entity
}

fn collider(app: &mut App, shape: Collider2D, position: Vec2) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(entity, shape);
    app.world.add_component(
        entity,
        GlobalTransform2D {
            position,
            ..Default::default()
        },
    );
    entity
}

fn contains(app: &App, point: Vec2) -> bool {
    app.world
        .resource::<NavigationWorld2D>()
        .get_query(0)
        .unwrap()
        .navmesh()
        .locate(point)
        .is_some()
}

fn bake(app: &mut App) {
    NavigationWorld2D::bake_scene(&mut app.world, 0).unwrap();
}

#[test]
fn closed_shapes_keep_their_outlines_offsets_and_world_transforms() {
    let cases = [
        (
            Collider2D::circle(1.0),
            Vec2::new(0.7, 0.0),
            Vec2::new(0.9, 0.9),
        ),
        (
            Collider2D::rect(Vec2::new(2.0, 0.5)),
            Vec2::new(1.8, 0.3),
            Vec2::new(0.0, 0.8),
        ),
        (
            Collider2D::capsule(2.0, 0.5),
            Vec2::new(0.3, 2.3),
            Vec2::new(0.45, 2.45),
        ),
        (
            Collider2D::capsule(0.0, 1.0),
            Vec2::new(0.7, 0.0),
            Vec2::new(0.9, 0.9),
        ),
        (
            Collider2D::polygon(vec![
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(1.0, 0.0),
                Vec2::ZERO,
                Vec2::new(0.0, 1.0),
                Vec2::new(-1.0, 1.0),
            ]),
            Vec2::new(-0.5, 0.5),
            Vec2::splat(0.5),
        ),
    ];
    for (shape, inside, outside) in cases {
        let mut app = app();
        surface(&mut app);
        let entity = collider(&mut app, shape, Vec2::ZERO);
        let transform = GlobalTransform2D {
            position: Vec2::new(3.0, 4.0),
            rotation: std::f32::consts::FRAC_PI_2,
            scale: Vec2::new(-2.0, 1.5),
        };
        app.world.add_component(entity, transform);
        let offset = Vec2::new(0.75, -0.5);
        app.world.add_component(
            entity,
            ColliderProps2D {
                offset,
                ..Default::default()
            },
        );
        bake(&mut app);
        assert!(!contains(
            &app,
            transform.affine().transform_point2(inside + offset)
        ));
        assert!(contains(
            &app,
            transform.affine().transform_point2(outside + offset)
        ));
        assert!(contains(&app, Vec2::ZERO));
    }
}

#[test]
fn edge_colliders_are_open_barriers_grown_by_the_agent_radius() {
    let mut app = app();
    surface(&mut app);
    app.world.resource_mut::<NavigationConfig>().agent_types[0].radius = 0.25;
    let entity = collider(
        &mut app,
        Collider2D::edge(vec![Vec2::new(-2.0, 0.0), Vec2::ZERO, Vec2::new(0.0, 2.0)]),
        Vec2::new(3.0, 4.0),
    );
    app.world.add_component(
        entity,
        ColliderProps2D {
            offset: Vec2::new(0.0, 1.0),
            ..Default::default()
        },
    );
    bake(&mut app);
    assert!(!contains(&app, Vec2::new(2.0, 5.1)));
    assert!(!contains(&app, Vec2::new(3.1, 6.0)));
    assert!(contains(&app, Vec2::new(2.0, 6.0)));
    let result = app
        .world
        .resource::<NavigationWorld2D>()
        .raycast(Vec2::new(2.0, 4.0), Vec2::new(2.0, 6.0), 0)
        .unwrap();
    assert!(!result.hit);
    assert!(result.position.y < 5.0);
}

#[test]
fn nearest_body_activity_layers_and_triggers_control_collection() {
    let mut app = app();
    surface(&mut app);
    let root = app.world.spawn();
    app.world.add_component(
        root,
        Rigidbody2D {
            body_type: BodyType2D::Static,
            ..Default::default()
        },
    );
    let middle = app.world.spawn();
    app.world.set_parent(middle, root);
    let entity = collider(&mut app, Collider2D::circle(1.0), Vec2::ZERO);
    app.world.set_parent(entity, middle);
    app.world.add_component(
        entity,
        ColliderProps2D {
            filter: CollisionFilter {
                membership: 2,
                mask: 0,
            },
            ..Default::default()
        },
    );
    app.world
        .resource_mut::<NavigationConfig2D>()
        .obstacle_layers = 2;
    bake(&mut app);
    assert!(!contains(&app, Vec2::ZERO));
    for body_type in [BodyType2D::Dynamic, BodyType2D::Kinematic] {
        app.world.add_component(
            middle,
            Rigidbody2D {
                body_type,
                ..Default::default()
            },
        );
        bake(&mut app);
        assert!(contains(&app, Vec2::ZERO));
    }
    app.world.add_component(
        middle,
        Rigidbody2D {
            body_type: BodyType2D::Static,
            ..Default::default()
        },
    );
    app.world
        .set_component_enabled::<Rigidbody2D>(middle, false);
    bake(&mut app);
    assert!(contains(&app, Vec2::ZERO));
    app.world.remove_component::<Rigidbody2D>(middle);
    app.world
        .resource_mut::<NavigationConfig2D>()
        .obstacle_layers = 1;
    bake(&mut app);
    assert!(contains(&app, Vec2::ZERO));
    app.world
        .resource_mut::<NavigationConfig2D>()
        .obstacle_layers = 2;
    app.world
        .get_component_mut::<ColliderProps2D>(entity)
        .unwrap()
        .is_trigger = true;
    bake(&mut app);
    assert!(contains(&app, Vec2::ZERO));
    app.world
        .get_component_mut::<ColliderProps2D>(entity)
        .unwrap()
        .is_trigger = false;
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
    let entity = collider(&mut app, Collider2D::circle(1.0), Vec2::ZERO);
    app.world.set_parent(entity, root);
    collider(&mut app, Collider2D::circle(1.0), Vec2::new(8.0, 0.0));
    let mut builder = NavMeshBuilder2D::new();
    builder.add_sources(&app.world, root);
    let agent = AgentType {
        radius: 0.0,
        ..Default::default()
    };
    let mesh = builder
        .bake(&agent, &NavMeshBakeSettings2D::default())
        .unwrap();
    assert!(mesh.locate(Vec2::ZERO).is_none());
    assert!(mesh.locate(Vec2::new(8.0, 0.0)).is_some());
    for mask in [0, 1] {
        builder.clear();
        builder.add_outline(&room(), 0);
        acacia_navigation2d::physics::collect_collider_obstacles(&app.world, mask, &mut builder);
        let mesh = builder
            .bake(&agent, &NavMeshBakeSettings2D::default())
            .unwrap();
        assert_eq!(mesh.locate(Vec2::ZERO).is_none(), mask == 1);
        assert_eq!(mesh.locate(Vec2::new(8.0, 0.0)).is_none(), mask == 1);
    }
}

fn tick(app: &mut App) {
    let timestep = app.world.resource_mut::<FixedTimestep>();
    timestep.accumulator = 1.0 / 60.0;
    timestep.delta_secs = 1.0 / 60.0;
    app.update();
}

#[test]
fn auto_bake_tracks_collider_changes_and_removal() {
    let mut app = app();
    surface(&mut app);
    let entity = collider(&mut app, Collider2D::circle(1.0), Vec2::ZERO);
    tick(&mut app);
    assert!(!contains(&app, Vec2::ZERO));
    let generation = app
        .world
        .resource::<NavigationWorld2D>()
        .navmesh_generation(0);
    tick(&mut app);
    assert_eq!(
        app.world
            .resource::<NavigationWorld2D>()
            .navmesh_generation(0),
        generation
    );
    app.world
        .get_component_mut::<GlobalTransform2D>(entity)
        .unwrap()
        .position
        .x = 8.0;
    tick(&mut app);
    assert!(contains(&app, Vec2::ZERO));
    assert!(!contains(&app, Vec2::new(8.0, 0.0)));
    app.world
        .add_component(entity, Collider2D::rect(Vec2::splat(2.0)));
    tick(&mut app);
    assert!(!contains(&app, Vec2::new(9.5, 0.0)));
    app.world
        .resource_mut::<NavigationConfig2D>()
        .obstacle_layers = 0;
    tick(&mut app);
    assert!(contains(&app, Vec2::new(8.0, 0.0)));
    app.world
        .resource_mut::<NavigationConfig2D>()
        .obstacle_layers = u32::MAX;
    tick(&mut app);
    assert!(!contains(&app, Vec2::new(8.0, 0.0)));
    app.world.despawn(entity);
    tick(&mut app);
    assert!(contains(&app, Vec2::new(8.0, 0.0)));
}
