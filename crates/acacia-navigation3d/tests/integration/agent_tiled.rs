//! Tile-aware NavMeshAgent3D integration. Spawns agents against a tiled
//! navmesh and verifies path generation matches the tiled mesh, tile
//! load/unload invalidates cached paths mid-traversal, and the
//! NavigationWorld3D dispatch picks the correct backend per agent type.

use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_app::App;
use acacia_ecs::{FixedTimestep, Transform3D};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::tiled::{TileCoord, mesh::TiledNavMesh};
use acacia_navigation3d::{NavBvh, NavigationWorld3D};
use acacia_navigation3d::{NavMeshAgent3D, NavigationPlugin3D};
use glam::{Quat, Vec3};

const FIXED_DT: f32 = 1.0 / 60.0;

/// Build a quad-cell grid covering `[0,0]-[width,depth]` on the XZ plane.
/// Each cell is one CCW quad sharing edges with its four neighbors so the
/// pathfinder can traverse any rectangle of cells.
fn build_quad_grid(width: usize, depth: usize) -> NavMesh3D {
    let cols = width + 1;
    let rows = depth + 1;
    let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32, 0.0, r as f32));
        }
    }
    let vidx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 };
    let pidx = |c: usize, r: usize| -> u32 { (r * width + c) as u32 };

    let mut polys: Vec<NavMeshPolygon3D> = Vec::with_capacity(width * depth);
    let mut areas: Vec<u8> = Vec::with_capacity(width * depth);
    for r in 0..depth {
        for c in 0..width {
            let mut vi = [NavMeshPolygon3D::SENTINEL; 6];
            vi[0] = vidx(c, r);
            vi[1] = vidx(c + 1, r);
            vi[2] = vidx(c + 1, r + 1);
            vi[3] = vidx(c, r + 1);
            let mut ns = [NavMeshPolygon3D::SENTINEL; 6];
            ns[0] = if r > 0 {
                pidx(c, r - 1)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            ns[1] = if c + 1 < width {
                pidx(c + 1, r)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            ns[2] = if r + 1 < depth {
                pidx(c, r + 1)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            ns[3] = if c > 0 {
                pidx(c - 1, r)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            polys.push(NavMeshPolygon3D {
                vertex_indices: vi,
                neighbors: ns,
                vertex_count: 4,
                area: AREA_WALKABLE,
            });
            areas.push(AREA_WALKABLE);
        }
    }
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polys, areas, bvh);
    mesh
}

/// Build a tiled navmesh by carving `cols x rows` 10x10 tiles out of a
/// shared parent grid. Each tile is `tile_size` world units; the parent grid
/// is sized so all tiles align cleanly on integer cell boundaries.
fn build_tile_strip(cols: i32, rows: i32, tile_size: f32, agent_type_id: u32) -> Arc<TiledNavMesh> {
    let cells = (tile_size as usize) * (cols.max(rows) as usize);
    let parent = build_quad_grid(cells, cells);
    let tiled = Arc::new(TiledNavMesh::new(tile_size, NavAgentTypeId::new(agent_type_id)));
    for z in 0..rows {
        for x in 0..cols {
            let coord = TileCoord::new(x, z);
            tiled.load_tile(
                coord,
                acacia_navigation3d::engine::tile_from_nav_mesh(&parent, coord, tile_size),
            );
        }
    }
    tiled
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
    app
}

fn spawn_agent_at(app: &mut App, position: Vec3, agent: NavMeshAgent3D) -> acacia_core::Entity {
    let entity = app.world.spawn();
    let local = Transform3D::identity().with_local_position(position.to_script());
    let global = acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE);
    app.world.insert(entity, local);
    app.world.insert(entity, global);
    app.world.insert(entity, agent);
    entity
}

/// Drive the schedule for one or more FixedUpdate ticks. Mirrors the helper
/// in `agent_movement.rs` so the agent system runs deterministically.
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
fn agent_paths_against_registered_tiled_nav_mesh() {
    // 1x1 tile of size 30 -> a single 30x30 grid covered by one tile.
    let mut app = make_test_app();
    let tiled = build_tile_strip(1, 1, 30.0, 0);
    {
        let mut nav = app.world.resource_mut::<NavigationWorld3D>();
        nav.register_tiled_nav_mesh(NavAgentTypeId::new(0), tiled.clone());
    }

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(4.0).unwrap();
    agent.set_stopping_distance(0.5).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector3::new(20.0, 0.0, 20.0)).unwrap();

    let entity = spawn_agent_at(&mut app, Vec3::new(2.0, 0.0, 2.0), agent);

    // Single tick is enough to resolve the path.
    tick(&mut app, 1);

    let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
    assert!(!agent.path().is_empty(), "agent should have a path after tick");
    // The agent must have observed the tiled mesh's generation -- non-zero
    // when a tiled mesh was used.
    assert_eq!(
        agent.last_tiled_generation(),
        tiled.generation(),
        "agent's last_tiled_generation should match the registered mesh"
    );
    assert!(agent.last_tiled_generation() > 0);
}

#[test]
fn tile_unload_during_traversal_invalidates_cached_path() {
    // 3x1 strip: tiles (0,0), (1,0), (2,0). Agent starts inside tile 0 and
    // heads for tile 2; the path crosses tile 1. Unloading tile 1 mid-path
    // must invalidate the agent's cached waypoints on the next tick.
    let mut app = make_test_app();
    let tiled = build_tile_strip(3, 1, 10.0, 0);
    {
        let mut nav = app.world.resource_mut::<NavigationWorld3D>();
        nav.register_tiled_nav_mesh(NavAgentTypeId::new(0), tiled.clone());
    }

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(4.0).unwrap();
    agent.set_stopping_distance(0.5).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector3::new(28.0, 0.0, 5.0)).unwrap();

    let entity = spawn_agent_at(&mut app, Vec3::new(2.0, 0.0, 5.0), agent);

    // First tick: agent picks up the tiled-mesh path.
    tick(&mut app, 1);
    let observed_before = {
        let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
        assert!(!agent.path().is_empty(), "agent should have a path before any unload");
        agent.last_tiled_generation()
    };
    assert!(observed_before > 0);

    // Unload the middle tile. The shared Arc means NavigationWorld3D sees the
    // bump immediately; the next agent tick must clear the cached path.
    assert!(tiled.unload_tile(TileCoord::new(1, 0)));
    let post_unload_gen = tiled.generation();
    assert!(post_unload_gen > observed_before);

    // Next tick: agent observes the bump, clears its cached path, tries to
    // re-path. The middle tile is gone so no valid corridor exists; the path
    // stays empty.
    tick(&mut app, 1);

    let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
    assert!(
        agent.path().is_empty(),
        "agent's path must be invalidated when the only crossing tile is unloaded"
    );
    assert_eq!(
        agent.last_tiled_generation(),
        post_unload_gen,
        "agent's last_tiled_generation must advance to the post-unload value"
    );
}

#[test]
fn tile_reload_during_traversal_resets_path_to_new_corridor() {
    // 3x1 strip again, but this time we unload then reload the middle tile.
    // The agent should recompute its corridor through the freshly-loaded
    // tile rather than continue on a stale path.
    let mut app = make_test_app();
    let tiled = build_tile_strip(3, 1, 10.0, 0);
    {
        let mut nav = app.world.resource_mut::<NavigationWorld3D>();
        nav.register_tiled_nav_mesh(NavAgentTypeId::new(0), tiled.clone());
    }

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(4.0).unwrap();
    agent.set_stopping_distance(0.5).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector3::new(28.0, 0.0, 5.0)).unwrap();

    let entity = spawn_agent_at(&mut app, Vec3::new(2.0, 0.0, 5.0), agent);
    tick(&mut app, 1);
    let observed_before = {
        let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
        agent.last_tiled_generation()
    };

    // Toggle the middle tile: unload + reload bumps the generation twice.
    let parent = build_quad_grid(30, 30);
    assert!(tiled.unload_tile(TileCoord::new(1, 0)));
    tiled.load_tile(
        TileCoord::new(1, 0),
        acacia_navigation3d::engine::tile_from_nav_mesh(&parent, TileCoord::new(1, 0), 10.0),
    );
    let new_gen = tiled.generation();
    assert!(new_gen > observed_before + 1);

    tick(&mut app, 1);
    let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
    assert!(
        !agent.path().is_empty(),
        "agent must successfully re-plan once the middle tile is back"
    );
    assert_eq!(agent.last_tiled_generation(), new_gen);
}

#[test]
fn mixed_registry_routes_per_agent_type() {
    // agent_type_id=0: single-mesh registration only.
    // agent_type_id=1: tiled registration only.
    // The two agents must each path successfully using the correct backend.
    let mut app = make_test_app();
    {
        let mut nav = app.world.resource_mut::<NavigationWorld3D>();
        acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), build_quad_grid(20, 20));
        let tiled = build_tile_strip(1, 1, 30.0, 1);
        nav.register_tiled_nav_mesh(NavAgentTypeId::new(1), tiled);
    }

    let mut single_agent = NavMeshAgent3D::default();
    single_agent.set_agent_type_id(NavAgentTypeId::new(0));
    single_agent.set_speed(4.0).unwrap();
    single_agent.set_stopping_distance(0.5).unwrap();
    single_agent.set_avoidance_enabled(false);
    single_agent.set_acceleration(100.0).unwrap();
    single_agent.set_destination(Vector3::new(18.0, 0.0, 18.0)).unwrap();
    let single_entity = spawn_agent_at(&mut app, Vec3::new(2.0, 0.0, 2.0), single_agent);

    let mut tiled_agent = NavMeshAgent3D::default();
    tiled_agent.set_agent_type_id(NavAgentTypeId::new(1));
    tiled_agent.set_speed(4.0).unwrap();
    tiled_agent.set_stopping_distance(0.5).unwrap();
    tiled_agent.set_avoidance_enabled(false);
    tiled_agent.set_acceleration(100.0).unwrap();
    tiled_agent.set_destination(Vector3::new(20.0, 0.0, 20.0)).unwrap();
    let tiled_entity = spawn_agent_at(&mut app, Vec3::new(2.0, 0.0, 2.0), tiled_agent);

    tick(&mut app, 1);

    let single_agent = app.world.get_component::<NavMeshAgent3D>(single_entity).unwrap();
    assert!(!single_agent.path().is_empty(), "single-mesh agent should have a path");
    assert_eq!(
        single_agent.last_tiled_generation(),
        0,
        "single-mesh agent must NOT observe a tiled generation (none registered for type 0)"
    );

    let tiled_agent = app.world.get_component::<NavMeshAgent3D>(tiled_entity).unwrap();
    assert!(!tiled_agent.path().is_empty(), "tiled agent should have a path");
    assert!(
        tiled_agent.last_tiled_generation() > 0,
        "tiled agent must observe the registered tiled generation"
    );
}

#[test]
fn async_paths_take_the_tiled_nav_mesh_as_sync_paths_do() {
    // The single mesh covers [0, 20]; the tiled one [0, 30]. A goal past 20
    // is reachable only through the tiled mesh.
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), build_quad_grid(20, 20));
    nav.register_tiled_nav_mesh(NavAgentTypeId::new(0), build_tile_strip(1, 1, 30.0, 0));
    let (start, goal) = (Vec3::new(2.0, 0.0, 2.0), Vec3::new(25.0, 0.0, 25.0));
    let expected = nav.find_path(start.to_script(), goal.to_script(), NavAgentTypeId::new(0));
    assert!(!expected.is_empty(), "the tiled mesh reaches the goal");

    let mut handle = nav.find_path_async(start.to_script(), goal.to_script(), NavAgentTypeId::new(0));
    let path = loop {
        if let Some(path) = handle.try_take() {
            break path;
        }
        std::thread::yield_now();
    };
    assert_eq!(path, expected);
}

#[test]
fn register_then_unregister_tiled_falls_back_to_single_mesh() {
    let mut app = make_test_app();
    {
        let mut nav = app.world.resource_mut::<NavigationWorld3D>();
        // Both a single-mesh and a tiled-mesh registered for the same agent
        // type. Initially the tiled path is used; after unregister, the
        // single-mesh path takes over.
        acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), build_quad_grid(20, 20));
        let tiled = build_tile_strip(1, 1, 30.0, 0);
        nav.register_tiled_nav_mesh(NavAgentTypeId::new(0), tiled);
    }

    let mut agent = NavMeshAgent3D::default();
    agent.set_speed(4.0).unwrap();
    agent.set_stopping_distance(0.5).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector3::new(18.0, 0.0, 18.0)).unwrap();
    let entity = spawn_agent_at(&mut app, Vec3::new(2.0, 0.0, 2.0), agent);

    tick(&mut app, 1);
    let observed_tiled_gen = {
        let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
        agent.last_tiled_generation()
    };
    assert!(observed_tiled_gen > 0);

    // Unregister and reset the path. The agent must re-plan through the
    // single-mesh backend.
    {
        let mut nav = app.world.resource_mut::<NavigationWorld3D>();
        assert!(nav.unregister_tiled_nav_mesh(NavAgentTypeId::new(0)).is_some());
    }
    {
        let mut agent = app.world.get_component_mut::<NavMeshAgent3D>(entity).unwrap();
        agent.set_destination(Vector3::new(15.0, 0.0, 15.0)).unwrap();
    }

    tick(&mut app, 1);
    let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
    assert!(
        !agent.path().is_empty(),
        "agent must re-plan against the single-mesh navmesh after tiled unregistration"
    );
    // The tiled generation observed during the new plan is 0 (no tiled mesh
    // registered for the type any more).
    assert_eq!(agent.last_tiled_generation(), 0);
}
