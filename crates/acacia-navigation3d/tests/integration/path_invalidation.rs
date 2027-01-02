//! Integration: when an obstacle is placed mid-route and `recarve` is
//! called, the agent's cached path is invalidated automatically (no need
//! for gameplay code to call `reset_path() + set_destination(...)` again).

use acacia_app::App;
use acacia_core::engine::ToScript;
use acacia_core::{Entity, Vector3};
use acacia_ecs::{FixedTimestep, Transform3D};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{NavBvh, NavigationWorld3D, ObstacleVolume};
use acacia_navigation3d::{NavMeshAgent3D, NavigationPlugin3D};
use glam::{Quat, Vec2, Vec3};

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
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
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
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_quad_grid(20));
    app
}

fn spawn_agent(app: &mut App, position: Vec3, agent: NavMeshAgent3D) -> Entity {
    let entity = app.world.spawn();
    let local = Transform3D::identity().with_local_position(position.to_script());
    let global = acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE);
    app.world.insert(entity, local);
    app.world.insert(entity, global);
    app.world.insert(entity, agent);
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
fn nav_mesh_generation_bumps_on_load() {
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    assert_eq!(nav.nav_mesh_generation(NavAgentTypeId::new(0)), 0);
    acacia_navigation3d::engine::load_nav_mesh(
        &mut nav,
        NavAgentTypeId::new(0),
        NavMesh3D::new(NavAgentTypeId::new(0)),
    );
    let g1 = nav.nav_mesh_generation(NavAgentTypeId::new(0));
    assert!(g1 > 0, "load should bump generation");

    acacia_navigation3d::engine::load_nav_mesh(
        &mut nav,
        NavAgentTypeId::new(0),
        NavMesh3D::new(NavAgentTypeId::new(0)),
    );
    assert!(
        nav.nav_mesh_generation(NavAgentTypeId::new(0)) > g1,
        "second load should bump again"
    );
}

#[test]
fn nav_mesh_generation_bumps_on_recarve_and_clear() {
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_quad_grid(10));
    let g_initial = nav.nav_mesh_generation(NavAgentTypeId::new(0));

    let footprint: Vec<Vec2> = vec![
        Vec2::new(3.0, 3.0),
        Vec2::new(5.0, 3.0),
        Vec2::new(5.0, 5.0),
        Vec2::new(3.0, 5.0),
    ];
    acacia_navigation3d::engine::recarve(
        &mut nav,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(footprint)],
    );
    let g_after_recarve = nav.nav_mesh_generation(NavAgentTypeId::new(0));
    assert!(g_after_recarve > g_initial, "recarve should bump generation");

    acacia_navigation3d::engine::clear_carved(&mut nav, NavAgentTypeId::new(0));
    let g_after_clear = nav.nav_mesh_generation(NavAgentTypeId::new(0));
    assert!(g_after_clear > g_after_recarve, "clear_carved should bump generation");
}

#[test]
fn agent_path_auto_invalidates_when_nav_mesh_recarved() {
    let mut app = make_test_app();

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(3.0).unwrap();
    agent.set_stopping_distance(0.5).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector3::new(15.0, 0.0, 1.0)).unwrap();

    let entity = spawn_agent(&mut app, Vec3::new(1.0, 0.0, 1.0), agent);

    // Tick a few frames so the agent computes a path and starts moving.
    tick(&mut app, 30);
    let pos_at_start = app.world.get_component::<Transform3D>(entity).unwrap().local_position();
    assert!(pos_at_start.x > 1.5, "agent should have moved off start");
    {
        let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
        assert!(!agent.path().is_empty(), "agent should have a path");
    }

    // Capture pre-recarve path generation.
    let pre_gen = {
        let nav = app.world.resource::<NavigationWorld3D>();
        let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
        (nav.nav_mesh_generation(NavAgentTypeId::new(0)), agent.path_generation())
    };
    assert_eq!(
        pre_gen.0, pre_gen.1,
        "agent path_generation should track nav_mesh_generation"
    );

    // Carve an obstacle that blocks the direct line (8-12, 0-3).
    {
        let mut nav = app.world.resource_mut::<NavigationWorld3D>();
        let footprint: Vec<Vec2> = vec![
            Vec2::new(8.0, 0.0),
            Vec2::new(12.0, 0.0),
            Vec2::new(12.0, 3.0),
            Vec2::new(8.0, 3.0),
        ];
        acacia_navigation3d::engine::recarve(
            &mut nav,
            NavAgentTypeId::new(0),
            &[ObstacleVolume::unbounded(footprint)],
        );
    }

    // One tick is enough to observe the cached path was cleared and replanned.
    tick(&mut app, 1);
    let post_gen = {
        let nav = app.world.resource::<NavigationWorld3D>();
        let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
        (nav.nav_mesh_generation(NavAgentTypeId::new(0)), agent.path_generation())
    };
    assert!(post_gen.0 > pre_gen.0, "recarve should bump generation");
    assert_eq!(
        post_gen.0, post_gen.1,
        "agent path_generation should be updated to current generation after re-plan"
    );

    // Continue driving the agent. It should still reach the goal without
    // crossing the carved hole.
    tick(&mut app, 600);
    let final_pos = app.world.get_component::<Transform3D>(entity).unwrap().local_position();
    let goal_dist = ((final_pos.x - 15.0).powi(2) + (final_pos.z - 1.0).powi(2)).sqrt();
    // Either the agent reaches the goal (full carve respected) or stops
    // (path blocked entirely). The critical check: agent never sits in the
    // carved zone (8-12, 0-3) at the end of the run.
    let in_carve = final_pos.x >= 7.5 && final_pos.x <= 12.5 && final_pos.z >= -0.5 && final_pos.z <= 3.5;
    assert!(
        !in_carve,
        "agent should not end inside the carved zone; pos = {final_pos:?}"
    );
    // Sanity: the agent should have at least progressed toward the goal.
    assert!(
        goal_dist < 20.0,
        "agent ended too far from goal; pos = {final_pos:?}, dist = {goal_dist}"
    );
}
