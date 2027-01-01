use super::*;
use crate::bvh::NavBvh;
use crate::nav_mesh::NavMeshPolygon3D;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_navigation::area::AREA_WALKABLE;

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
    let agent = NavAgentTypeId(3);
    let start = Vec3::new(2.0, 0.0, 1.0);
    let end = Vec3::new(2.0, 0.0, 10.0);
    assert_eq!(
        NavigationWorld3D::new().raycast(start.to_script(), end.to_script(), agent),
        None
    );

    let world = square_world(agent);
    let hit = world
        .raycast(start.to_script(), end.to_script(), agent)
        .expect("the ray leaves the square");
    assert!(
        (hit.position.to_glam() - Vec3::new(2.0, 0.0, 4.0)).length() < 1e-5,
        "{hit:?}"
    );
    assert!((hit.normal.to_glam() - Vec3::Z).length() < 1e-5, "{hit:?}");
    assert!((hit.distance - 3.0).abs() < 1e-5, "{hit:?}");
    assert_eq!(hit.polygon_index, u32::MAX);
    assert_eq!(hit.area, NavAreaId::default());

    assert_eq!(
        world.raycast(Vector3::new(1.0, 0.0, 1.0), Vector3::new(3.0, 0.0, 3.0), agent),
        None,
        "a ray that stays on the navmesh leaves it nowhere"
    );
    assert_eq!(
        world.raycast(start.to_script(), end.to_script(), NavAgentTypeId(0)),
        None,
        "other agent types have no navmesh"
    );
}

#[test]
fn find_path_async_resolves_to_the_path_find_path_finds() {
    let agent = NavAgentTypeId(3);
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

    let mut unloaded = world.find_path_async(start.to_script(), goal.to_script(), NavAgentTypeId(0));
    assert!(unloaded.is_complete(), "an agent type with no navmesh resolves at once");
    assert!(unloaded.try_take().expect("an empty path").is_empty());
}

#[test]
fn async_paths_share_a_few_worker_threads() {
    let agent = NavAgentTypeId(3);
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
