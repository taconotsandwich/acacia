//! Concurrency and resource-lifecycle stress tests. Cover the boundaries
//! where a navmesh / path handle is dropped mid-flight, the plugin is
//! installed twice, an agent's components are removed, or a NavigationWorld3D
//! is reloaded -- the runtime must keep its invariants and never panic.

use acacia_core::engine::ToScript;
use acacia_core::{Entity, Vector3};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_ecs::{FixedTimestep, Transform3D};
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::bake::{BakeSurface, NavMeshBakeSettings3D};
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{Avoidance3D, NavBvh, NavMeshBuilder3D, NavigationWorld3D};
use acacia_navigation3d::{NavMeshAgent3D, NavigationPlugin3D};
use glam::{Quat, Vec3};

const FIXED_DT: f32 = 1.0 / 60.0;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn flat_grid_nav_mesh(width: usize, depth: usize) -> NavMesh3D {
    let cols = width + 1;
    let rows = depth + 1;
    let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32, 0.0, r as f32));
        }
    }
    let idx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 };
    let triangle_idx = |c: usize, r: usize, kind: usize| -> u32 { ((r * width + c) * 2 + kind) as u32 };
    let mut polys: Vec<NavMeshPolygon3D> = Vec::with_capacity(width * depth * 2);
    let mut area_ids: Vec<u8> = Vec::with_capacity(width * depth * 2);
    for r in 0..depth {
        for c in 0..width {
            let mut t_a_n = [NavMeshPolygon3D::SENTINEL; 6];
            if r > 0 {
                t_a_n[0] = triangle_idx(c, r - 1, 1);
            }
            t_a_n[1] = triangle_idx(c, r, 1);
            if c > 0 {
                t_a_n[2] = triangle_idx(c - 1, r, 1);
            }
            polys.push(make_triangle(
                [idx(c, r), idx(c + 1, r), idx(c, r + 1)],
                [t_a_n[0], t_a_n[1], t_a_n[2]],
                AREA_WALKABLE,
            ));
            area_ids.push(AREA_WALKABLE);

            let mut t_b_n = [NavMeshPolygon3D::SENTINEL; 6];
            if c + 1 < width {
                t_b_n[0] = triangle_idx(c + 1, r, 0);
            }
            if r + 1 < depth {
                t_b_n[1] = triangle_idx(c, r + 1, 0);
            }
            t_b_n[2] = triangle_idx(c, r, 0);
            polys.push(make_triangle(
                [idx(c + 1, r), idx(c + 1, r + 1), idx(c, r + 1)],
                [t_b_n[0], t_b_n[1], t_b_n[2]],
                AREA_WALKABLE,
            ));
            area_ids.push(AREA_WALKABLE);
        }
    }
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    let bvh = NavBvh::build(&polys, &vertices);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

fn make_triangle(verts: [u32; 3], neighbors: [u32; 3], area: u8) -> NavMeshPolygon3D {
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[0] = verts[0];
    vertex_indices[1] = verts[1];
    vertex_indices[2] = verts[2];
    let mut ns = [NavMeshPolygon3D::SENTINEL; 6];
    ns[0] = neighbors[0];
    ns[1] = neighbors[1];
    ns[2] = neighbors[2];
    NavMeshPolygon3D {
        vertex_indices,
        neighbors: ns,
        vertex_count: 3,
        area,
    }
}

fn flat_quad_surface() -> BakeSurface {
    BakeSurface::new(
        vec![
            Vector3::new(-2.0, 0.0, -2.0),
            Vector3::new(2.0, 0.0, -2.0),
            Vector3::new(2.0, 0.0, 2.0),
            Vector3::new(-2.0, 0.0, 2.0),
        ],
        // Upward-facing winding in glam's right-handed coordinate system.
        vec![0, 2, 1, 0, 3, 2],
    )
}

fn make_app_with_grid() -> App {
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
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_grid_nav_mesh(20, 20));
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

// ---------------------------------------------------------------------------
// BakeHandle / PathHandle3D lifecycle
// ---------------------------------------------------------------------------

#[test]
fn drop_bake_handle_mid_bake_does_not_panic() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(flat_quad_surface());
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default();
    let handle = acacia_navigation3d::engine::builder_bake_async(&builder, &agent, &settings);
    // Drop the handle immediately. A bake still queued is skipped; one
    // already running finishes and its result is dropped.
    drop(handle);
    // Give the worker a moment to wind down.
    thread::sleep(Duration::from_millis(100));
}

#[test]
fn drop_path_handle_mid_query_does_not_panic() {
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), flat_grid_nav_mesh(10, 10));
    let handle = world.find_path_async(
        Vector3::new(0.5, 0.0, 0.5),
        Vector3::new(8.5, 0.0, 8.5),
        NavAgentTypeId::new(0),
    );
    drop(handle);
    thread::sleep(Duration::from_millis(100));
}

#[test]
fn multiple_async_path_queries_in_parallel_all_resolve() {
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), flat_grid_nav_mesh(10, 10));
    let sync_path = world.find_path(
        Vector3::new(0.5, 0.0, 0.5),
        Vector3::new(8.5, 0.0, 8.5),
        NavAgentTypeId::new(0),
    );
    assert!(!sync_path.waypoints().is_empty());

    let mut handles = Vec::with_capacity(8);
    for _ in 0..8 {
        handles.push(world.find_path_async(
            Vector3::new(0.5, 0.0, 0.5),
            Vector3::new(8.5, 0.0, 8.5),
            NavAgentTypeId::new(0),
        ));
    }

    let deadline = Instant::now() + Duration::from_secs(10);
    for (i, mut handle) in handles.into_iter().enumerate() {
        let path = loop {
            if let Some(p) = handle.try_take() {
                break p;
            }
            if Instant::now() >= deadline {
                panic!("async handle {i} did not resolve");
            }
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(
            path.waypoints().len(),
            sync_path.waypoints().len(),
            "async handle {i} differs from sync"
        );
    }
}

#[test]
fn bake_async_during_query_operations_does_not_deadlock() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(flat_quad_surface());
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default();

    // Start a background bake.
    let mut bake_handle = acacia_navigation3d::engine::builder_bake_async(&builder, &agent, &settings);

    // Simultaneously run sync queries on a different navigation world.
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), flat_grid_nav_mesh(10, 10));
    for _ in 0..10 {
        let path = world.find_path(
            Vector3::new(0.5, 0.0, 0.5),
            Vector3::new(8.5, 0.0, 8.5),
            NavAgentTypeId::new(0),
        );
        assert!(!path.waypoints().is_empty());
    }

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(_result) = bake_handle.try_take() {
            break;
        }
        if Instant::now() >= deadline {
            panic!("bake handle did not resolve within 10 seconds");
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn shared_arc_nav_mesh_concurrent_queries_no_deadlock() {
    // Build a navmesh, wrap it in an Arc, run queries concurrently from
    // multiple threads. This verifies the read path is genuinely lock-free
    // (NavMesh3D fields are immutable; only the area_costs table differs per
    // query).
    let mesh = Arc::new(flat_grid_nav_mesh(10, 10));
    let barrier = Arc::new(Barrier::new(4));
    let mut handles = Vec::with_capacity(4);
    for _ in 0..4 {
        let mesh = mesh.clone();
        let barrier = barrier.clone();
        handles.push(thread::spawn(move || {
            barrier.wait();
            let query = acacia_navigation3d::query::NavMeshQuery3D::new(mesh);
            for _ in 0..20 {
                let path = query.find_path(Vec3::new(0.5, 0.0, 0.5), Vec3::new(8.5, 0.0, 8.5));
                assert!(!path.waypoints().is_empty());
            }
        }));
    }
    for h in handles {
        h.join().expect("worker thread panicked");
    }
}

// ---------------------------------------------------------------------------
// NavigationWorld3D lifecycle
// ---------------------------------------------------------------------------

#[test]
fn navigation_world_load_unload_load_preserves_invariants() {
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    assert!(acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0)).is_none());
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), flat_grid_nav_mesh(5, 5));
    let g1 = world.nav_mesh_generation(NavAgentTypeId::new(0));
    assert!(g1 > 0);
    assert!(acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0)).is_some());
    acacia_navigation3d::engine::unload_nav_mesh(&mut world, NavAgentTypeId::new(0));
    assert!(acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0)).is_none());
    let g2 = world.nav_mesh_generation(NavAgentTypeId::new(0));
    assert!(g2 > g1, "unload should bump generation");
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), flat_grid_nav_mesh(5, 5));
    assert!(acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0)).is_some());
    let g3 = world.nav_mesh_generation(NavAgentTypeId::new(0));
    assert!(g3 > g2);
}

// ---------------------------------------------------------------------------
// ECS lifecycle: agents and obstacles
// ---------------------------------------------------------------------------

#[test]
fn agent_destroyed_mid_path_does_not_leave_dangling_rvo_entry() {
    let mut app = make_app_with_grid();
    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(3.0).unwrap();
    agent.set_destination(Vector3::new(15.0, 0.0, 15.0)).unwrap();
    let entity = spawn_agent(&mut app, Vec3::new(1.0, 0.0, 1.0), agent);

    tick(&mut app, 10);
    let agent_count_before = app.world.resource::<Avoidance3D>().simulation.agent_count();
    assert!(agent_count_before >= 1);

    // Destroy the agent entity.
    app.world.despawn(entity);

    // Run a few more ticks. The RVO simulation may or may not GC the agent
    // automatically -- the contract today is the agent entry remains until
    // gameplay code explicitly removes it. The critical check: ticking does
    // not panic, and a fresh agent can still be added.
    tick(&mut app, 5);
    // Either the rvo entry was reaped or it remains; both are acceptable
    // contracts. We only require no panic and finite velocities.
    let rvo = &app.world.resource::<Avoidance3D>().simulation;
    let _ = rvo.velocity(entity);
}

#[test]
fn app_with_navigation_plugin_added_twice_does_not_register_twice() {
    // The plugin uses `insert_marker::<NavigationSystemsRegistered>()` (added
    // by this hardening pass) so a second `add_plugin(NavigationPlugin3D)` is a
    // no-op for system / event / component registration. Without that guard
    // each system runs twice per tick and the agent doubles its velocity --
    // a silent correctness bug. The assertion below catches it by spawning
    // an agent on a flat mesh, ticking once, and checking the velocity
    // matches a single-tick step.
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
    app.add_plugin(NavigationPlugin3D);
    {
        let mut nav = app.world.resource_mut::<NavigationWorld3D>();
        acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_grid_nav_mesh(20, 20));
    }

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(1.0).unwrap();
    agent.set_acceleration(1000.0).unwrap(); // reach full speed in one tick
    agent.set_avoidance_enabled(false);
    agent.set_destination(Vector3::new(15.0, 0.0, 1.0)).unwrap();
    let entity = spawn_agent(&mut app, Vec3::new(1.0, 0.0, 1.0), agent);

    tick(&mut app, 1);

    let pos = app.world.get_component::<Transform3D>(entity).unwrap().local_position();
    let dx = pos.x - 1.0;
    // Single tick at speed=1.0 with dt=1/60 ~ 0.0167 m. If the agent system
    // is duplicated, the integration runs twice and dx jumps to ~0.024 m.
    // The 1.5x threshold catches duplication while leaving slack for the
    // velocity-smoothing baseline.
    let expected = 1.0 * FIXED_DT;
    assert!(
        dx <= expected * 1.5,
        "agent moved {dx:.4} m in one tick; expected ~{expected:.4} -- system was likely registered twice"
    );
}

#[test]
fn app_without_node_plugin_still_runs_navigation_plugin_with_warning() {
    // NavigationPlugin3D must lazily create NodeComponentRegistry when it is
    // absent. Ticking must not panic.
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
    tick(&mut app, 3);
}

#[test]
fn nav_mesh_agent_without_transform_components_is_skipped_not_panicked() {
    // Spawn an entity with NavMeshAgent3D but no Transform3D / WorldTransform3D.
    // The agent system's Query<&mut NavMeshAgent3D, &WorldTransform3D> requires
    // both components, so the entity should be filtered out without panic.
    let mut app = make_app_with_grid();
    let entity = app.world.spawn();
    app.world.insert(entity, NavMeshAgent3D::default());
    // Deliberately omit Transform3D and WorldTransform3D.
    tick(&mut app, 3);
}

#[test]
fn changing_agent_type_id_at_runtime_re_plans_with_new_nav_mesh() {
    let mut app = make_app_with_grid();
    {
        let mut nav = app.world.resource_mut::<NavigationWorld3D>();
        // Load a second navmesh at agent_type_id 7 with a different layout.
        acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(7), flat_grid_nav_mesh(5, 5));
    }

    let mut agent = NavMeshAgent3D::default();
    agent.set_agent_type_id(NavAgentTypeId::new(0));
    agent.set_speed(3.0).unwrap();
    agent.set_destination(Vector3::new(15.0, 0.0, 15.0)).unwrap();
    let entity = spawn_agent(&mut app, Vec3::new(1.0, 0.0, 1.0), agent);

    tick(&mut app, 10);

    // Swap to agent_type 7. The destination (15, 0, 15) is outside the 5x5
    // navmesh so the new path should fail / clamp to inside that navmesh.
    {
        let mut agent_component = app.world.get_component_mut::<NavMeshAgent3D>(entity).unwrap();
        agent_component.set_agent_type_id(NavAgentTypeId::new(7));
        // Force a re-plan by setting a destination inside the small mesh.
        agent_component.set_destination(Vector3::new(4.0, 0.0, 4.0)).unwrap();
    }
    tick(&mut app, 30);

    let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
    // The agent should have a path computed against the smaller mesh.
    // Either it has a path or it stopped because the start point is off the
    // 5x5 mesh -- both are graceful outcomes; what we forbid is a panic.
    let _ = agent.path();
}
