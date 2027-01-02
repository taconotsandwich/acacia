use acacia_app::App;
use acacia_core::engine::{ToGlam, ToScript, script_slice};
use acacia_core::{Entity, Vector2};
use acacia_ecs::{FixedTimestep, WorldTransform2D};
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation2d::{
    NavMeshAgent2D, NavMeshBakeSettings2D, NavMeshBuilder2D, NavMeshObstacle2D, NavMeshSource2D, NavMeshSurface2D,
    NavigationPlugin2D, NavigationSettings2D, NavigationWorld2D, ObstacleShape2D, SourceOutline, engine,
};
use glam::Vec2;
use serde::Deserialize;
use serde::de::value::{Error, MapDeserializer};

const DT: f32 = 1.0 / 60.0;

fn rectangle(min: Vec2, max: Vec2) -> Vec<Vec2> {
    vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)]
}

/// The bake settings of a project file that holds `max_verts_per_poly`, which
/// can be a number the setter refuses.
fn bake_settings(max_verts_per_poly: u8) -> NavMeshBakeSettings2D {
    let fields = std::iter::once(("max_verts_per_poly", max_verts_per_poly));
    NavMeshBakeSettings2D::deserialize(MapDeserializer::<_, Error>::new(fields)).unwrap()
}

fn app() -> App {
    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(FixedTimestep {
        max_iterations: 1,
        ..Default::default()
    });
    app.add_plugin(NavigationPlugin2D);
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![AgentType {
        radius: 0.0,
        ..Default::default()
    }];
    app
}

fn tick(app: &mut App) {
    let mut timestep = app.world.resource_mut::<FixedTimestep>();
    timestep.accumulator = DT;
    timestep.delta_secs = DT;
    app.update();
}

fn surface(app: &mut App) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        NavMeshSurface2D::default().with_outline(rectangle(Vec2::ZERO, Vec2::splat(10.0)).to_script()),
    );
    entity
}

fn obstacle(app: &mut App, position: Vec2, half_extents: Vec2, carve: bool) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        NavMeshObstacle2D::default()
            .with_shape(ObstacleShape2D::box_shape(half_extents.to_script()))
            .unwrap()
            .with_carve(carve),
    );
    app.world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(position, 0.0, glam::Vec2::ONE),
    );
    entity
}

fn generation(app: &App) -> u32 {
    app.world
        .resource::<NavigationWorld2D>()
        .nav_mesh_generation(NavAgentTypeId::new(0))
}

fn contains(app: &App, point: Vec2, id: u32) -> bool {
    engine::query(&app.world.resource::<NavigationWorld2D>(), NavAgentTypeId::new(id))
        .is_some_and(|query| query.nav_mesh().locate(point).is_some())
}

#[test]
fn auto_bake_runs_before_agents_and_stable_scenes_keep_their_generation() {
    let mut app = app();
    surface(&mut app);
    let agent = app.world.spawn();
    let mut component = NavMeshAgent2D::default();
    component.set_destination(Vector2::splat(8.0)).unwrap();
    app.world.add_component(agent, component);
    app.world.add_component(
        agent,
        acacia_ecs::engine::world_transform_2d(Vec2::ONE, 0.0, glam::Vec2::ONE),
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
        .resource_mut::<NavigationSettings>()
        .agent_types
        .push(AgentType {
            id: NavAgentTypeId::new(3),
            radius: 1.0,
            ..Default::default()
        });
    let source = app.world.spawn();
    app.world.add_component(
        source,
        NavMeshSource2D {
            outlines: vec![SourceOutline {
                points: rectangle(Vec2::ZERO, Vec2::splat(10.0)),
                area: NavAreaId::new(2).unwrap(),
            }],
            obstructions: Vec::new(),
        },
    );
    app.world.add_component(source, WorldTransform2D::identity());
    tick(&mut app);
    assert!(contains(&app, Vec2::splat(0.5), 0));
    assert!(!contains(&app, Vec2::splat(0.5), 3));
    let mut global = app.world.get_component_mut::<WorldTransform2D>(source).unwrap();
    *global = acacia_ecs::engine::world_transform_2d(Vec2::splat(20.0), global.rotation(), global.scale().to_glam());
    tick(&mut app);
    assert_eq!(generation(&app), 2);
    assert!(!contains(&app, Vec2::splat(5.0), 0));
    assert!(contains(&app, Vec2::splat(25.0), 0));
    app.world.get_component_mut::<NavMeshSource2D>(source).unwrap().outlines[0].area = NavAreaId::new(4).unwrap();
    app.world.resource_mut::<NavigationSettings2D>().bake = bake_settings(3);
    app.world.resource_mut::<NavigationSettings>().agent_types.pop();
    tick(&mut app);
    let nav_world = app.world.resource::<NavigationWorld2D>();
    assert_eq!(nav_world.loaded_agent_types(), vec![NavAgentTypeId::new(0)]);
    assert!(
        engine::query(&nav_world, NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh()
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
    app.world.resource_mut::<NavigationSettings2D>().auto_bake = false;
    tick(&mut app);
    assert_eq!(generation(&app), 0);
    app.world.resource_mut::<NavigationSettings2D>().auto_bake = true;
    tick(&mut app);
    assert_eq!(generation(&app), 1);
    app.world.resource_mut::<NavigationSettings2D>().bake = bake_settings(2);
    tick(&mut app);
    assert_eq!(generation(&app), 1);
    assert!(contains(&app, Vec2::ONE, 0));
    app.world.resource_mut::<NavigationSettings2D>().bake = bake_settings(6);
    tick(&mut app);
    assert_eq!(generation(&app), 2);
    app.world.set_component_enabled::<NavMeshSurface2D>(entity, false);
    tick(&mut app);
    assert!(!contains(&app, Vec2::ONE, 0));
    app.world.set_component_enabled::<NavMeshSurface2D>(entity, true);
    tick(&mut app);
    assert!(contains(&app, Vec2::ONE, 0));
}

#[test]
fn empty_scene_does_not_unload_a_manually_loaded_mesh() {
    let mut app = app();
    let mut builder = NavMeshBuilder2D::new();
    builder.add_outline(
        script_slice(&rectangle(Vec2::ZERO, Vec2::splat(10.0))),
        NavAreaId::WALKABLE,
    );
    let mesh = engine::builder_bake(
        &builder,
        &AgentType {
            radius: 0.0,
            ..Default::default()
        },
        &NavMeshBakeSettings2D::default(),
    )
    .unwrap();
    engine::load_nav_mesh(
        &mut app.world.resource_mut::<NavigationWorld2D>(),
        NavAgentTypeId::new(0),
        mesh.clone(),
    );
    tick(&mut app);
    assert_eq!(generation(&app), 1);
    let entity = surface(&mut app);
    tick(&mut app);
    engine::load_nav_mesh(
        &mut app.world.resource_mut::<NavigationWorld2D>(),
        NavAgentTypeId::new(0),
        mesh,
    );
    app.world.despawn(entity);
    tick(&mut app);
    assert_eq!(generation(&app), 3);
    assert!(contains(&app, Vec2::ONE, 0));
}

#[test]
fn static_obstacles_rebake_and_carving_uses_the_baked_radius_and_vertex_cap() {
    let mut app = app();
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![
        AgentType {
            radius: 0.0,
            ..Default::default()
        },
        AgentType {
            id: NavAgentTypeId::new(1),
            radius: 0.5,
            ..Default::default()
        },
    ];
    app.world.resource_mut::<NavigationSettings2D>().bake = bake_settings(3);
    surface(&mut app);
    let entity = obstacle(&mut app, Vec2::splat(5.0), Vec2::ONE, false);
    tick(&mut app);
    assert!(!contains(&app, Vec2::splat(5.0), 0));
    let mut wt = app.world.get_component_mut::<WorldTransform2D>(entity).unwrap();
    *wt = acacia_ecs::engine::world_transform_2d(
        wt.position().to_glam().with_x(8.0),
        wt.rotation(),
        wt.scale().to_glam(),
    );
    tick(&mut app);
    assert!(contains(&app, Vec2::splat(5.0), 0));
    app.world
        .get_component_mut::<NavMeshObstacle2D>(entity)
        .unwrap()
        .set_carve(true);
    tick(&mut app);
    assert!(contains(&app, Vec2::new(6.75, 5.0), 0));
    assert!(!contains(&app, Vec2::new(6.75, 5.0), 1));
    let nav_world = app.world.resource::<NavigationWorld2D>();
    for id in [0, 1] {
        assert!(
            engine::query(&nav_world, NavAgentTypeId::new(id))
                .unwrap()
                .nav_mesh()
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
    assert!(engine::query(&app.world.resource::<NavigationWorld2D>(), NavAgentTypeId::new(0)).is_none());
    assert_eq!(
        app.world.resource::<NavigationWorld2D>().loaded_agent_types(),
        vec![NavAgentTypeId::new(0)]
    );
    let initial = generation(&app);
    for x in [5.04, 5.08] {
        let mut wt = app.world.get_component_mut::<WorldTransform2D>(entity).unwrap();
        *wt = acacia_ecs::engine::world_transform_2d(
            wt.position().to_glam().with_x(x),
            wt.rotation(),
            wt.scale().to_glam(),
        );
        tick(&mut app);
        assert_eq!(generation(&app), initial);
    }
    let mut wt = app.world.get_component_mut::<WorldTransform2D>(entity).unwrap();
    *wt = acacia_ecs::engine::world_transform_2d(
        wt.position().to_glam().with_x(5.12),
        wt.rotation(),
        wt.scale().to_glam(),
    );
    tick(&mut app);
    assert_eq!(generation(&app), initial + 1);
    app.world.set_component_enabled::<NavMeshObstacle2D>(entity, false);
    tick(&mut app);
    assert!(contains(&app, Vec2::splat(5.0), 0));
    app.world.set_component_enabled::<NavMeshObstacle2D>(entity, true);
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
        NavMeshSource2D {
            outlines: vec![SourceOutline {
                points: rectangle(Vec2::ZERO, Vec2::splat(10.0)),
                area: NavAreaId::new(3).unwrap(),
            }],
            obstructions: Vec::new(),
        },
    );
    app.world
        .resource_mut::<NavAreaCosts>()
        .set(NavAgentTypeId::new(0), NavAreaId::new(3).unwrap(), 7.0)
        .unwrap();
    let entity = obstacle(&mut app, Vec2::splat(5.0), Vec2::new(2.0, 0.5), true);
    tick(&mut app);
    assert!(!contains(&app, Vec2::new(6.5, 5.0), 0));
    assert!(contains(&app, Vec2::new(5.0, 6.5), 0));
    let mut global = app.world.get_component_mut::<WorldTransform2D>(entity).unwrap();
    *global = acacia_ecs::engine::world_transform_2d(
        global.position().to_glam(),
        std::f32::consts::FRAC_PI_2,
        global.scale().to_glam(),
    );
    tick(&mut app);
    assert!(contains(&app, Vec2::new(6.5, 5.0), 0));
    assert!(!contains(&app, Vec2::new(5.0, 6.5), 0));
    let mut global = app.world.get_component_mut::<WorldTransform2D>(entity).unwrap();
    *global = acacia_ecs::engine::world_transform_2d(global.position().to_glam(), global.rotation(), Vec2::splat(0.5));
    tick(&mut app);
    assert!(contains(&app, Vec2::new(5.0, 6.5), 0));
    app.world
        .get_component_mut::<NavMeshObstacle2D>(entity)
        .unwrap()
        .set_shape(ObstacleShape2D::circle(4.0))
        .unwrap();
    tick(&mut app);
    assert!(!contains(&app, Vec2::new(5.0, 6.5), 0));
    app.world.resource_mut::<NavigationSettings2D>().auto_bake = false;
    app.world
        .get_component_mut::<NavMeshObstacle2D>(entity)
        .unwrap()
        .set_carve(false);
    tick(&mut app);
    assert!(contains(&app, Vec2::new(5.0, 6.5), 0));
    assert_eq!(
        engine::query(&app.world.resource::<NavigationWorld2D>(), NavAgentTypeId::new(0))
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
        NavMeshSurface2D::default()
            .with_outline(rectangle(Vec2::new(5.0, 0.0), Vec2::splat(10.0)).to_script())
            .with_area_override(Some(NavAreaId::new(3).unwrap())),
    );
    obstacle(&mut app, Vec2::splat(5.0), Vec2::splat(1.0), true);
    tick(&mut app);
    let path = app.world.resource::<NavigationWorld2D>().find_path(
        Vector2::new(1.0, 5.0),
        Vector2::new(9.0, 5.0),
        NavAgentTypeId::new(0),
    );
    assert!(path.is_complete());
    assert!(path.waypoints().len() > 2);
    app.world
        .get_component_mut::<NavMeshSurface2D>(entity)
        .unwrap()
        .set_outline(rectangle(Vec2::ZERO, Vec2::splat(12.0)).to_script());
    tick(&mut app);
    assert!(!contains(&app, Vec2::splat(5.0), 0));
    let nav_world = app.world.resource::<NavigationWorld2D>();
    assert!(
        nav_world
            .find_path(Vector2::new(1.0, 5.0), Vector2::new(11.0, 5.0), NavAgentTypeId::new(0))
            .is_complete()
    );
}

#[test]
fn carving_49_box_obstacles_cuts_holes_and_routes_around_them() {
    let cells = 7_usize;
    let cell = 10.0_f32;
    let size = cells as f32 * cell;
    let mut app = app();
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![AgentType::default()];

    let floor = app.world.spawn();
    app.world.add_component(
        floor,
        NavMeshSurface2D::default().with_outline(rectangle(Vec2::ZERO, Vec2::splat(size)).to_script()),
    );
    for row in (0..cells).step_by(5) {
        let bottom = (row as f32 * cell - 1.0).max(0.0);
        let road = app.world.spawn();
        app.world.add_component(
            road,
            NavMeshSurface2D::default()
                .with_outline(rectangle(Vec2::new(0.0, bottom), Vec2::new(size, bottom + 2.0)).to_script())
                .with_area_override(Some(NavAreaId::new(3).unwrap())),
        );
    }

    let mut positions = Vec::with_capacity(cells * cells);
    for index in 0..cells * cells {
        let middle = (Vec2::new((index % cells) as f32, (index / cells) as f32) + 0.5) * cell;
        let position = middle + Vec2::from_angle(index as f32 * 0.9) * ((index % 7) as f32 / 7.0);
        let rotation = (index % 11) as f32 * 0.3;
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            NavMeshObstacle2D::default()
                .with_shape(ObstacleShape2D::box_shape(Vector2::new(2.0, 1.0)))
                .unwrap()
                .with_carve(true),
        );
        app.world.add_component(
            entity,
            acacia_ecs::engine::world_transform_2d(position, rotation, Vec2::ONE),
        );
        positions.push(position);
    }

    tick(&mut app);
    tick(&mut app);

    let nav_world = app.world.resource::<NavigationWorld2D>();
    let stats = engine::nav_mesh_stats(&nav_world, NavAgentTypeId::new(0)).expect("navmesh loaded");
    assert!(
        stats.polygon_count as usize > cells * cells,
        "expected carved holes (> {} polygons), got {}",
        cells * cells,
        stats.polygon_count
    );
    for &position in &positions {
        assert!(
            !contains(&app, position, 0),
            "carved box obstacle at {position} is still walkable"
        );
    }
    let path = nav_world.find_path(
        Vector2::new(1.0, 1.0),
        Vector2::splat(size - 1.0),
        NavAgentTypeId::new(0),
    );
    assert!(path.is_complete(), "path across carved boxes should be complete");

    let center_obstacle = positions[24];
    let left = center_obstacle - Vec2::new(4.5, 0.0);
    let right = center_obstacle + Vec2::new(4.5, 0.0);
    assert!(
        nav_world
            .raycast(left.to_script(), right.to_script(), NavAgentTypeId::new(0))
            .is_some(),
        "ray across carved box must stop at its carved boundary"
    );
    let detour = nav_world.find_path(left.to_script(), right.to_script(), NavAgentTypeId::new(0));
    assert!(detour.is_complete(), "path around carved box must be complete");
    assert!(
        detour.waypoints().len() > 2,
        "path must route around carved box instead of crossing straight through"
    );
}
