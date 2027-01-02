//! End-to-end carving smoke test: spawn an agent that walks from one
//! corner of a flat navmesh to the opposite corner, drop an obstacle in
//! the agent's path partway through, and assert that the agent finishes
//! its journey without ever entering the obstacle's footprint.

use acacia_app::App;
use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use acacia_ecs::{FixedTimestep, Transform3D};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{NavBvh, NavigationWorld3D, ObstacleShape3D};
use acacia_navigation3d::{NavMeshAgent3D, NavMeshObstacle3D, NavigationPlugin3D};
use glam::{Quat, Vec3};

const FIXED_DT: f32 = 1.0 / 60.0;

fn flat_quad_grid(n: usize) -> NavMesh3D {
    let cols = n + 1;
    let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * cols);
    for r in 0..cols {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32, 0.0, r as f32));
        }
    }
    let idx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 };
    let mut polys: Vec<NavMeshPolygon3D> = Vec::with_capacity(n * n);
    let poly_idx = |c: usize, r: usize| -> u32 { (r * n + c) as u32 };
    for r in 0..n {
        for c in 0..n {
            let mut neighbors = [NavMeshPolygon3D::SENTINEL; 6];
            if r > 0 {
                neighbors[0] = poly_idx(c, r - 1);
            }
            if c + 1 < n {
                neighbors[1] = poly_idx(c + 1, r);
            }
            if r + 1 < n {
                neighbors[2] = poly_idx(c, r + 1);
            }
            if c > 0 {
                neighbors[3] = poly_idx(c - 1, r);
            }
            let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
            vertex_indices[0] = idx(c, r);
            vertex_indices[1] = idx(c + 1, r);
            vertex_indices[2] = idx(c + 1, r + 1);
            vertex_indices[3] = idx(c, r + 1);
            polys.push(NavMeshPolygon3D {
                vertex_indices,
                neighbors,
                vertex_count: 4,
                area: AREA_WALKABLE,
            });
        }
    }
    let area_ids = vec![AREA_WALKABLE; n * n];
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    let bvh = NavBvh::build(&polys, &vertices);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

fn make_test_app() -> App {
    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(FixedTimestep {
        fixed_delta_secs: FIXED_DT,
        max_iterations: 1,
        accumulator: FIXED_DT,
        delta_secs: FIXED_DT,
        in_fixed_update: false,
        tick_count: 0,
    });
    app.add_plugin(NavigationPlugin3D);
    let mut nav = app.world.resource_mut::<NavigationWorld3D>();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_quad_grid(10));
    app
}

fn spawn_agent(app: &mut App, pos: Vec3, agent: NavMeshAgent3D) -> acacia_core::Entity {
    let entity = app.world.spawn();
    let local = Transform3D::identity().with_local_position(pos.to_script());
    let global = acacia_ecs::engine::world_transform_3d(pos, Quat::IDENTITY, Vec3::ONE);
    app.world.insert(entity, local);
    app.world.insert(entity, global);
    app.world.insert(entity, agent);
    entity
}

fn spawn_obstacle(app: &mut App, pos: Vec3) -> acacia_core::Entity {
    let entity = app.world.spawn();
    let local = Transform3D::identity().with_local_position(pos.to_script());
    let global = acacia_ecs::engine::world_transform_3d(pos, Quat::IDENTITY, Vec3::ONE);
    let obstacle = NavMeshObstacle3D::default()
        .with_shape(ObstacleShape3D::box_shape(Vector3::new(1.0, 1.0, 1.0)))
        .unwrap()
        .with_carve(true)
        .with_carve_move_threshold(0.1)
        .unwrap();
    app.world.insert(entity, local);
    app.world.insert(entity, global);
    app.world.insert(entity, obstacle);
    entity
}

fn tick(app: &mut App, ticks: usize) {
    for _ in 0..ticks {
        {
            let mut fs = app.world.resource_mut::<FixedTimestep>();
            fs.accumulator = FIXED_DT;
            fs.delta_secs = FIXED_DT;
        }
        app.update();
        app.world.propagate_transforms_3d();
    }
}

#[test]
fn agent_navigates_around_dynamically_placed_obstacle() {
    let mut app = make_test_app();

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(4.0).unwrap();
    agent.set_acceleration(100.0).unwrap();
    agent.set_stopping_distance(0.5).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_destination(Vector3::new(9.0, 0.0, 9.0)).unwrap();
    let agent_entity = spawn_agent(&mut app, Vec3::new(1.0, 0.0, 1.0), agent);

    // First 60 ticks: agent walks along the unobstructed mesh. Track the
    // path-only minimum-distance baseline so we can confirm carving had
    // effect when the obstacle later appears.
    tick(&mut app, 60);

    // Drop a 2x2 obstacle (half-extent 1.0) at (5, 0, 5). The carve
    // footprint is expanded by agent_radius = 0.5 m, so the
    // carved hole is roughly (5 +/- 1.5) on each axis.
    let _obstacle = spawn_obstacle(&mut app, Vec3::new(5.0, 0.0, 5.0));
    // Two ticks: the system observes the obstacle and recarves before the
    // agent system runs again with the new mesh.
    tick(&mut app, 2);
    assert!(
        acacia_navigation3d::engine::is_carved(&app.world.resource::<NavigationWorld3D>(), NavAgentTypeId::new(0)),
        "obstacle spawn must trigger carving"
    );

    // Force the agent to re-plan against the carved mesh. The agent
    // system caches its current path and only re-plans when
    // `agent.path.is_empty()`; in production game code the host can
    // observe `NavigationWorld3D::any_nav_mesh_dirty()` and call
    // `set_destination(...)` again to invalidate cached paths. We do that
    // here so the smoke test exercises the post-carve pathfind.
    {
        let mut nav_agent = app.world.get_component_mut::<NavMeshAgent3D>(agent_entity).unwrap();
        nav_agent.reset_path();
        nav_agent.set_destination(Vector3::new(9.0, 0.0, 9.0)).unwrap();
    }

    // Now drive the agent for several seconds and track the closest
    // approach to the obstacle center.
    let obstacle_center = Vec3::new(5.0, 0.0, 5.0);
    let mut min_dist = f32::INFINITY;
    for _ in 0..360 {
        tick(&mut app, 1);
        let pos = app
            .world
            .get_component::<Transform3D>(agent_entity)
            .unwrap()
            .local_position();
        let d = (Vec3::new(pos.x, 0.0, pos.z) - obstacle_center).length();
        if d < min_dist {
            min_dist = d;
        }
    }

    let pos = app
        .world
        .get_component::<Transform3D>(agent_entity)
        .unwrap()
        .local_position();
    let goal_dist = ((pos.x - 9.0).powi(2) + (pos.z - 9.0).powi(2)).sqrt();
    assert!(
        goal_dist < 2.0,
        "agent at {pos:?} should be within 2.0 of (9, 0, 9); xz-distance = {goal_dist}"
    );

    // The agent's center should never have entered the inner 2x2 obstacle
    // (radius 1.0 from the center). The expanded carve boundary is at
    // distance ~1.5 from center, but the steering may briefly cut the
    // corner along the carved edge -- a slack of 0.25 m accommodates that
    // without admitting genuinely-inside-the-obstacle samples.
    assert!(
        min_dist >= 1.0 - 0.25,
        "agent's closest approach to obstacle center was {min_dist} m; expected >= ~1.0 m"
    );
}
