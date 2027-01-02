use super::*;
use crate::bvh::NavBvh;
use crate::nav_mesh::NavMeshPolygon3D;
use crate::tiled::TileCoord;
use crate::tiled::format::{NavMeshTile, TilePortal};
use acacia_core::engine::{ToGlam, ToScript};
use acacia_navigation::area::{AREA_WALKABLE, NavAreaId};

/// A world with one 4 m square at y = 0, covering x and z in [0, 4], loaded
/// for `agent_type_id`. Every edge of the square is a navmesh boundary.
fn square_world(agent_type_id: NavAgentTypeId) -> NavigationWorld3D {
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 4.0),
        Vec3::new(0.0, 0.0, 4.0),
    ];
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[..4].copy_from_slice(&[0, 1, 2, 3]);
    let polygons = vec![NavMeshPolygon3D {
        vertex_indices,
        vertex_count: 4,
        area: AREA_WALKABLE,
        ..Default::default()
    }];
    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh3D::new(agent_type_id);
    mesh.set_for_test(vertices, polygons, vec![AREA_WALKABLE], bvh);
    let mut world = NavigationWorld3D::new();
    world.load_nav_mesh(agent_type_id, mesh);
    world
}

#[test]
fn raycast_reports_where_the_ray_leaves_the_navmesh() {
    let agent = NavAgentTypeId::new(3);
    let start = Vec3::new(2.0, 0.0, 1.0);
    let end = Vec3::new(2.0, 0.0, 10.0);
    let reason = |world: &NavigationWorld3D, agent| {
        world
            .raycast(start.to_script(), end.to_script(), agent)
            .map(|hit| hit.reason)
    };
    assert_eq!(
        reason(&NavigationWorld3D::new(), agent),
        Some(NavRaycastReason::NoNavMesh)
    );

    let world = square_world(agent);
    let hit = world
        .raycast(start.to_script(), end.to_script(), agent)
        .expect("the ray leaves the square");
    assert!(
        (hit.point.to_glam() - Vec3::new(2.0, 0.0, 4.0)).length() < 1e-5,
        "{hit:?}"
    );
    assert!((hit.normal.to_glam() - Vec3::Z).length() < 1e-5, "{hit:?}");
    assert!((hit.distance - 3.0).abs() < 1e-5, "{hit:?}");
    assert_eq!(hit.reason, NavRaycastReason::Edge);

    assert_eq!(
        world.raycast(Vector3::new(1.0, 0.0, 1.0), Vector3::new(3.0, 0.0, 3.0), agent),
        None,
        "a ray that stays on the navmesh leaves it nowhere"
    );
    assert_eq!(
        reason(&world, NavAgentTypeId::new(0)),
        Some(NavRaycastReason::NoNavMesh),
        "other agent types have no navmesh"
    );
}

#[test]
fn find_path_async_resolves_to_the_path_find_path_finds() {
    let agent = NavAgentTypeId::new(3);
    let start = Vec3::new(0.5, 0.0, 0.5);
    let goal = Vec3::new(3.5, 0.0, 3.5);
    let world = square_world(agent);

    let mut handle = world.find_path_async(start.to_script(), goal.to_script(), agent);
    while !handle.is_complete() {
        std::thread::yield_now();
    }
    let path = handle.try_take().expect("a complete handle yields its path");
    assert_eq!(path, world.find_path(start.to_script(), goal.to_script(), agent));
    assert!(!path.is_empty());
    assert!(handle.try_take().is_none(), "a path is taken once");

    let mut unloaded = world.find_path_async(start.to_script(), goal.to_script(), NavAgentTypeId::new(0));
    assert!(unloaded.is_complete(), "an agent type with no navmesh resolves at once");
    assert!(unloaded.try_take().expect("an empty path").is_empty());
}

#[test]
fn async_paths_share_a_few_worker_threads() {
    let agent = NavAgentTypeId::new(3);
    let (start, goal) = (Vec3::new(0.5, 0.0, 0.5), Vec3::new(3.5, 0.0, 3.5));
    let world = square_world(agent);
    let expected = world.find_path(start.to_script(), goal.to_script(), agent);

    let handles: Vec<PathHandle3D> = (0..16)
        .map(|_| world.find_path_async(start.to_script(), goal.to_script(), agent))
        .collect();
    let workers = world.path_workers.worker_count();
    assert!(
        (1..=MAX_PATH_WORKERS).contains(&workers),
        "{workers} threads for 16 queries"
    );
    for mut handle in handles {
        let path = loop {
            if let Some(path) = handle.try_take() {
                break path;
            }
            std::thread::yield_now();
        };
        assert_eq!(path, expected);
    }
}

/// Two 4 m squares side by side along x in two tiles, the second of `area`.
fn tiled_squares(agent_type_id: NavAgentTypeId, area: u8) -> TiledNavMesh {
    let tiled = TiledNavMesh::new(4.0, agent_type_id);
    for (x, area) in [(0, AREA_WALKABLE), (1, area)] {
        let min = 4.0 * x as f32;
        let vertices = vec![
            Vec3::new(min, 0.0, 0.0),
            Vec3::new(min + 4.0, 0.0, 0.0),
            Vec3::new(min + 4.0, 0.0, 4.0),
            Vec3::new(min, 0.0, 4.0),
        ];
        let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
        vertex_indices[..4].copy_from_slice(&[0, 1, 2, 3]);
        let polygons = vec![NavMeshPolygon3D {
            vertex_indices,
            vertex_count: 4,
            area,
            ..Default::default()
        }];
        let bvh = NavBvh::build(&polygons, &vertices);
        let mut mesh = NavMesh3D::new(agent_type_id);
        mesh.set_for_test(vertices, polygons, vec![area], bvh);
        let coord = TileCoord::new(x, 0);
        let mut tile = NavMeshTile::empty(coord, (Vec3::new(min, 0.0, 0.0), Vec3::new(min + 4.0, 0.0, 4.0)));
        tile.mesh = mesh;
        tile.portals.push(TilePortal {
            from_poly: 0,
            to_tile: TileCoord::new(1 - x, 0),
            edge_a: Vec3::new(4.0, 0.0, 0.0),
            edge_b: Vec3::new(4.0, 0.0, 4.0),
        });
        tiled.load_tile(coord, tile);
    }
    tiled
}

#[test]
fn a_raycast_crosses_from_tile_to_tile_and_stops_at_the_last_edge() {
    let agent = NavAgentTypeId::new(3);
    let tiled = Arc::new(tiled_squares(agent, AREA_WALKABLE));
    let mut world = NavigationWorld3D::new();
    world.register_tiled_nav_mesh(agent, tiled.clone());
    let start = Vector3::new(1.0, 0.0, 1.0);

    assert_eq!(world.raycast(start, Vector3::new(7.0, 0.0, 2.0), agent), None);

    let hit = world
        .raycast(start, Vector3::new(20.0, 0.0, 1.0), agent)
        .expect("the ray leaves the second tile");
    assert_eq!(hit.reason, NavRaycastReason::Edge);
    assert!(
        (hit.point.to_glam() - Vec3::new(8.0, 0.0, 1.0)).length() < 1e-5,
        "{hit:?}"
    );
    assert!((hit.distance - 7.0).abs() < 1e-5, "{hit:?}");

    assert!(tiled.unload_tile(TileCoord::new(1, 0)));
    let hit = world
        .raycast(start, Vector3::new(7.0, 0.0, 1.0), agent)
        .expect("the second tile is gone");
    assert!(
        (hit.point.to_glam() - Vec3::new(4.0, 0.0, 1.0)).length() < 1e-5,
        "{hit:?}"
    );

    let off_mesh = Vector3::new(50.0, 0.0, 50.0);
    assert_eq!(
        world.raycast(off_mesh, start, agent).map(|hit| (hit.point, hit.reason)),
        Some((off_mesh, NavRaycastReason::StartOffMesh))
    );
}

#[test]
fn tiled_paths_and_walkable_points_follow_the_area_costs_of_the_agent_type() {
    let agent = NavAgentTypeId::new(3);
    let area = NavAreaId::new(5).unwrap();
    let mut world = NavigationWorld3D::new();
    world.register_tiled_nav_mesh(agent, Arc::new(tiled_squares(agent, area.value())));
    let (start, goal) = (Vector3::new(1.0, 0.0, 2.0), Vector3::new(6.0, 0.0, 2.0));
    assert!(world.find_path(start, goal, agent).is_complete());
    assert_eq!(world.nearest_walkable(goal, agent), Some(goal));

    let mut costs = NavAreaCosts::default();
    costs.set(agent, area, 0.0).unwrap();
    world.sync_area_costs(&costs);

    assert!(world.find_path(start, goal, agent).is_empty());
    let mut handle = world.find_path_async(start, goal, agent);
    while !handle.is_complete() {
        std::thread::yield_now();
    }
    assert!(handle.try_take().expect("the handle is complete").is_empty());
    assert_eq!(
        world.nearest_walkable(Vector3::new(5.0, 0.0, 2.0), agent),
        Some(Vector3::new(4.0, 0.0, 2.0))
    );
}

#[test]
fn points_and_reachability_come_from_the_tiled_navmesh() {
    let agent = NavAgentTypeId::new(3);
    let area = NavAreaId::new(5).unwrap();
    let mut world = square_world(agent);
    let tiled = Arc::new(tiled_squares(agent, area.value()));
    world.register_tiled_nav_mesh(agent, tiled.clone());
    let (start, goal) = (Vector3::new(1.0, 0.0, 2.0), Vector3::new(6.0, 0.0, 2.0));

    let hit = world
        .sample_position(Vector3::new(6.0, 1.0, 2.0), 1.5, agent)
        .expect("the second tile is below");
    assert_eq!((hit.position, hit.distance, hit.area), (goal, 1.0, area));
    assert_eq!(world.sample_position(Vector3::new(6.0, 1.0, 2.0), 0.5, agent), None);
    assert!(world.is_reachable(start, goal, agent));

    assert!(tiled.unload_tile(TileCoord::new(1, 0)));
    let beyond = Vector3::new(7.5, 0.0, 2.0);
    assert!(!world.is_reachable(start, beyond, agent));

    world.unregister_tiled_nav_mesh(agent);
    assert!(world.is_reachable(start, Vector3::new(3.0, 0.0, 3.0), agent));
}
