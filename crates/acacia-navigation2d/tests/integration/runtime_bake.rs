use acacia_app::{App, Time};
use acacia_core::Entity;
use acacia_ecs::{FixedTimestep, GlobalTransform2D};
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::config::NavigationConfig;
use acacia_navigation2d::{
    NavMeshAgent2D, NavMeshBakeSettings2D, NavMeshBuilder2D, NavMeshObstacle2D, NavMeshSource,
    NavMeshSurface2D, NavigationConfig2D, NavigationPlugin2D, NavigationWorld2D, ObstacleShape2D,
    SourceOutline,
};
use glam::Vec2;

const DT: f32 = 1.0 / 60.0;

fn rectangle(min: Vec2, max: Vec2) -> Vec<Vec2> {
    vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)]
}

fn app() -> App {
    let mut app = App::new();
    app.add_resource(Time::new());
    app.add_resource(FixedTimestep {
        max_iterations: 1,
        ..Default::default()
    });
    app.add_plugin(NavigationPlugin2D);
    app.world
        .register_component::<GlobalTransform2D>("GlobalTransform2D");
    app.world.resource_mut::<NavigationConfig>().agent_types = vec![AgentType {
        radius: 0.0,
        ..Default::default()
    }];
    app
}

fn tick(app: &mut App) {
    let timestep = app.world.resource_mut::<FixedTimestep>();
    timestep.accumulator = DT;
    timestep.delta_secs = DT;
    app.update();
}

fn surface(app: &mut App) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        NavMeshSurface2D {
            outline: rectangle(Vec2::ZERO, Vec2::splat(10.0)),
            ..Default::default()
        },
    );
    entity
}

fn obstacle(app: &mut App, position: Vec2, half_extents: Vec2, carve: bool) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        NavMeshObstacle2D {
            shape: ObstacleShape2D::Box { half_extents },
            carve,
            ..Default::default()
        },
    );
    app.world.add_component(
        entity,
        GlobalTransform2D {
            position,
            ..Default::default()
        },
    );
    entity
}

fn generation(app: &App) -> u32 {
    app.world
        .resource::<NavigationWorld2D>()
        .navmesh_generation(0)
}

fn contains(app: &App, point: Vec2, id: u32) -> bool {
    app.world
        .resource::<NavigationWorld2D>()
        .get_query(id)
        .is_some_and(|query| query.navmesh().locate(point).is_some())
}

#[test]
fn auto_bake_runs_before_agents_and_stable_scenes_keep_their_generation() {
    let mut app = app();
    surface(&mut app);
    let agent = app.world.spawn();
    let mut component = NavMeshAgent2D::default();
    component.set_destination(Vec2::splat(8.0));
    app.world.add_component(agent, component);
    app.world.add_component(
        agent,
        GlobalTransform2D {
            position: Vec2::ONE,
            ..Default::default()
        },
    );
    tick(&mut app);
    assert_eq!(generation(&app), 1);
    assert!(
        !app.world
            .get_component::<NavMeshAgent2D>(agent)
            .unwrap()
            .path()
            .is_empty()
    );
    tick(&mut app);
    assert_eq!(generation(&app), 1);
}

#[test]
fn auto_bake_tracks_sources_transforms_settings_and_removed_agent_types() {
    let mut app = app();
    app.world
        .resource_mut::<NavigationConfig>()
        .agent_types
        .push(AgentType {
            id: 3,
            radius: 1.0,
            ..Default::default()
        });
    let source = app.world.spawn();
    app.world.add_component(
        source,
        NavMeshSource {
            outlines: vec![SourceOutline {
                points: rectangle(Vec2::ZERO, Vec2::splat(10.0)),
                area: 2,
            }],
            obstructions: Vec::new(),
        },
    );
    app.world
        .add_component(source, GlobalTransform2D::identity());
    tick(&mut app);
    assert!(contains(&app, Vec2::splat(0.5), 0));
    assert!(!contains(&app, Vec2::splat(0.5), 3));
    app.world
        .get_component_mut::<GlobalTransform2D>(source)
        .unwrap()
        .position = Vec2::splat(20.0);
    tick(&mut app);
    assert_eq!(generation(&app), 2);
    assert!(!contains(&app, Vec2::splat(5.0), 0));
    assert!(contains(&app, Vec2::splat(25.0), 0));
    app.world
        .get_component_mut::<NavMeshSource>(source)
        .unwrap()
        .outlines[0]
        .area = 4;
    app.world
        .resource_mut::<NavigationConfig2D>()
        .bake
        .max_verts_per_poly = 3;
    app.world
        .resource_mut::<NavigationConfig>()
        .agent_types
        .pop();
    tick(&mut app);
    let nav_world = app.world.resource::<NavigationWorld2D>();
    assert_eq!(nav_world.loaded_agent_types(), vec![0]);
    assert!(
        nav_world
            .get_query(0)
            .unwrap()
            .navmesh()
            .polygons()
            .iter()
            .all(|polygon| polygon.area == 4 && polygon.vertex_indices.len() <= 3)
    );
    drop(nav_world);
    app.world.despawn(source);
    tick(&mut app);
    assert!(
        app.world
            .resource::<NavigationWorld2D>()
            .loaded_agent_types()
            .is_empty()
    );
}

#[test]
fn disabled_auto_bake_and_invalid_inputs_preserve_the_loaded_mesh() {
    let mut app = app();
    let entity = surface(&mut app);
    app.world.resource_mut::<NavigationConfig2D>().auto_bake = false;
    tick(&mut app);
    assert_eq!(generation(&app), 0);
    app.world.resource_mut::<NavigationConfig2D>().auto_bake = true;
    tick(&mut app);
    assert_eq!(generation(&app), 1);
    app.world
        .resource_mut::<NavigationConfig2D>()
        .bake
        .max_verts_per_poly = 2;
    tick(&mut app);
    assert_eq!(generation(&app), 1);
    assert!(contains(&app, Vec2::ONE, 0));
    app.world
        .resource_mut::<NavigationConfig2D>()
        .bake
        .max_verts_per_poly = 6;
    tick(&mut app);
    assert_eq!(generation(&app), 2);
    app.world
        .set_component_enabled::<NavMeshSurface2D>(entity, false);
    tick(&mut app);
    assert!(!contains(&app, Vec2::ONE, 0));
    app.world
        .set_component_enabled::<NavMeshSurface2D>(entity, true);
    tick(&mut app);
    assert!(contains(&app, Vec2::ONE, 0));
}

#[test]
fn empty_scene_does_not_unload_a_manually_loaded_mesh() {
    let mut app = app();
    let mut builder = NavMeshBuilder2D::new();
    builder.add_outline(&rectangle(Vec2::ZERO, Vec2::splat(10.0)), 0);
    let mesh = builder
        .bake(
            &AgentType {
                radius: 0.0,
                ..Default::default()
            },
            &NavMeshBakeSettings2D::default(),
        )
        .unwrap();
    app.world
        .resource_mut::<NavigationWorld2D>()
        .load_navmesh(0, mesh.clone());
    tick(&mut app);
    assert_eq!(generation(&app), 1);
    let entity = surface(&mut app);
    tick(&mut app);
    app.world
        .resource_mut::<NavigationWorld2D>()
        .load_navmesh(0, mesh);
    app.world.despawn(entity);
    tick(&mut app);
    assert_eq!(generation(&app), 3);
    assert!(contains(&app, Vec2::ONE, 0));
}

#[test]
fn static_obstacles_rebake_and_carving_uses_the_baked_radius_and_vertex_cap() {
    let mut app = app();
    app.world.resource_mut::<NavigationConfig>().agent_types = vec![
        AgentType {
            radius: 0.0,
            ..Default::default()
        },
        AgentType {
            id: 1,
            radius: 0.5,
            ..Default::default()
        },
    ];
    app.world
        .resource_mut::<NavigationConfig2D>()
        .bake
        .max_verts_per_poly = 3;
    surface(&mut app);
    let entity = obstacle(&mut app, Vec2::splat(5.0), Vec2::ONE, false);
    tick(&mut app);
    assert!(!contains(&app, Vec2::splat(5.0), 0));
    app.world
        .get_component_mut::<GlobalTransform2D>(entity)
        .unwrap()
        .position
        .x = 8.0;
    tick(&mut app);
    assert!(contains(&app, Vec2::splat(5.0), 0));
    app.world
        .get_component_mut::<NavMeshObstacle2D>(entity)
        .unwrap()
        .carve = true;
    tick(&mut app);
    assert!(contains(&app, Vec2::new(6.75, 5.0), 0));
    assert!(!contains(&app, Vec2::new(6.75, 5.0), 1));
    let nav_world = app.world.resource::<NavigationWorld2D>();
    for id in [0, 1] {
        assert!(
            nav_world
                .get_query(id)
                .unwrap()
                .navmesh()
                .polygons()
                .iter()
                .all(|polygon| polygon.vertex_indices.len() <= 3)
        );
    }
}

#[test]
fn carving_accumulates_small_moves_and_restores_fully_blocked_meshes() {
    let mut app = app();
    surface(&mut app);
    let entity = obstacle(&mut app, Vec2::splat(5.0), Vec2::splat(20.0), true);
    tick(&mut app);
    assert!(
        app.world
            .resource::<NavigationWorld2D>()
            .get_query(0)
            .is_none()
    );
    assert_eq!(
        app.world
            .resource::<NavigationWorld2D>()
            .loaded_agent_types(),
        vec![0]
    );
    let initial = generation(&app);
    for x in [5.04, 5.08] {
        app.world
            .get_component_mut::<GlobalTransform2D>(entity)
            .unwrap()
            .position
            .x = x;
        tick(&mut app);
        assert_eq!(generation(&app), initial);
    }
    app.world
        .get_component_mut::<GlobalTransform2D>(entity)
        .unwrap()
        .position
        .x = 5.12;
    tick(&mut app);
    assert_eq!(generation(&app), initial + 1);
    app.world
        .set_component_enabled::<NavMeshObstacle2D>(entity, false);
    tick(&mut app);
    assert!(contains(&app, Vec2::splat(5.0), 0));
    app.world
        .set_component_enabled::<NavMeshObstacle2D>(entity, true);
    tick(&mut app);
    assert!(!contains(&app, Vec2::splat(5.0), 0));
    app.world.despawn(entity);
    tick(&mut app);
    assert!(contains(&app, Vec2::splat(5.0), 0));
}

#[test]
fn carving_tracks_rotation_scale_shape_and_toggle_and_preserves_area_costs() {
    let mut app = app();
    let source = app.world.spawn();
    app.world.add_component(
        source,
        NavMeshSource {
            outlines: vec![SourceOutline {
                points: rectangle(Vec2::ZERO, Vec2::splat(10.0)),
                area: 3,
            }],
            obstructions: Vec::new(),
        },
    );
    app.world
        .resource_mut::<NavAreaCosts>()
        .set(0, 3, 7.0)
        .unwrap();
    let entity = obstacle(&mut app, Vec2::splat(5.0), Vec2::new(2.0, 0.5), true);
    tick(&mut app);
    assert!(!contains(&app, Vec2::new(6.5, 5.0), 0));
    assert!(contains(&app, Vec2::new(5.0, 6.5), 0));
    app.world
        .get_component_mut::<GlobalTransform2D>(entity)
        .unwrap()
        .rotation = std::f32::consts::FRAC_PI_2;
    tick(&mut app);
    assert!(contains(&app, Vec2::new(6.5, 5.0), 0));
    assert!(!contains(&app, Vec2::new(5.0, 6.5), 0));
    app.world
        .get_component_mut::<GlobalTransform2D>(entity)
        .unwrap()
        .scale = Vec2::splat(0.5);
    tick(&mut app);
    assert!(contains(&app, Vec2::new(5.0, 6.5), 0));
    app.world
        .get_component_mut::<NavMeshObstacle2D>(entity)
        .unwrap()
        .shape = ObstacleShape2D::Circle { radius: 4.0 };
    tick(&mut app);
    assert!(!contains(&app, Vec2::new(5.0, 6.5), 0));
    app.world.resource_mut::<NavigationConfig2D>().auto_bake = false;
    app.world
        .get_component_mut::<NavMeshObstacle2D>(entity)
        .unwrap()
        .carve = false;
    tick(&mut app);
    assert!(contains(&app, Vec2::new(5.0, 6.5), 0));
    assert_eq!(
        app.world
            .resource::<NavigationWorld2D>()
            .get_query(0)
            .unwrap()
            .area_cost(3),
        7.0
    );
}

#[test]
fn recarving_relinks_area_seams_and_new_loads_receive_stationary_obstacles() {
    let mut app = app();
    let entity = surface(&mut app);
    let other = app.world.spawn();
    app.world.add_component(
        other,
        NavMeshSurface2D {
            outline: rectangle(Vec2::new(5.0, 0.0), Vec2::splat(10.0)),
            area_override: Some(3),
            ..Default::default()
        },
    );
    obstacle(&mut app, Vec2::splat(5.0), Vec2::splat(1.0), true);
    tick(&mut app);
    let path = app.world.resource::<NavigationWorld2D>().find_path(
        Vec2::new(1.0, 5.0),
        Vec2::new(9.0, 5.0),
        0,
    );
    assert!(path.is_complete());
    assert!(path.waypoints().len() > 2);
    app.world
        .get_component_mut::<NavMeshSurface2D>(entity)
        .unwrap()
        .outline = rectangle(Vec2::ZERO, Vec2::splat(12.0));
    tick(&mut app);
    assert!(!contains(&app, Vec2::splat(5.0), 0));
    let nav_world = app.world.resource::<NavigationWorld2D>();
    assert!(
        nav_world
            .find_path(Vec2::new(1.0, 5.0), Vec2::new(11.0, 5.0), 0)
            .is_complete()
    );
}
