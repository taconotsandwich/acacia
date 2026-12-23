use super::*;

/// Squares at `[0, 1]²` and `[1, 2] x [0, 1]`, the second with area 3.
fn two_squares(agent_type_id: u32) -> NavMesh2D {
    let square = |min: Vec2| vec![min, min + Vec2::X, min + Vec2::ONE, min + Vec2::Y];
    NavMesh2D::from_convex_polygons(
        NavAgentTypeId(agent_type_id),
        &[(square(Vec2::ZERO), 0), (square(Vec2::X), 3)],
    )
    .expect("the test mesh is valid")
}

const START: Vec2 = Vec2::new(0.5, 0.5);
const GOAL: Vec2 = Vec2::new(1.5, 0.5);

#[test]
fn loads_and_unloads_bump_the_generation() {
    let mut world = NavigationWorld2D::new();
    assert_eq!(world.nav_mesh_generation(NavAgentTypeId(3)), 0);

    world.load_nav_mesh(NavAgentTypeId(3), two_squares(3));
    world.load_nav_mesh(NavAgentTypeId(1), two_squares(1));
    assert_eq!(world.nav_mesh_generation(NavAgentTypeId(3)), 1);
    assert_eq!(world.loaded_agent_types(), vec![NavAgentTypeId(1), NavAgentTypeId(3)]);

    world.load_nav_mesh(NavAgentTypeId(3), two_squares(3));
    assert_eq!(world.nav_mesh_generation(NavAgentTypeId(3)), 2);

    world.unload_nav_mesh(NavAgentTypeId(3));
    assert_eq!(world.nav_mesh_generation(NavAgentTypeId(3)), 3);
    assert!(world.query(NavAgentTypeId(3)).is_none());
    assert_eq!(world.loaded_agent_types(), vec![NavAgentTypeId(1)]);
    assert_eq!(world.nav_mesh_generation(NavAgentTypeId(1)), 1);
}

#[test]
fn queries_answer_through_the_agent_type_nav_mesh() {
    let mut world = NavigationWorld2D::new();
    world.load_nav_mesh(NavAgentTypeId(2), two_squares(2));
    let query = world.query(NavAgentTypeId(2)).expect("loaded");

    assert_eq!(
        world.find_path(START, GOAL, NavAgentTypeId(2)),
        query.find_path(START, GOAL)
    );
    assert_eq!(
        world.sample_position(Vec2::new(0.5, -0.5), 1.0, NavAgentTypeId(2)),
        query.sample_position(Vec2::new(0.5, -0.5), 1.0)
    );
    assert_eq!(
        world.raycast(START, GOAL, NavAgentTypeId(2)),
        None,
        "a ray that reaches its end on the navmesh leaves it nowhere"
    );
    let outside = Vec2::new(0.5, 3.0);
    let ray = query.raycast(START, outside);
    let hit = world
        .raycast(START, outside, NavAgentTypeId(2))
        .expect("the ray leaves the navmesh");
    assert_eq!(
        (hit.position, hit.normal, hit.distance),
        (ray.position, ray.normal, ray.distance)
    );
    assert_eq!(hit.polygon_index, u32::MAX);
    assert_eq!(hit.area, NavAreaId::default());
    assert!(world.is_reachable(START, GOAL, NavAgentTypeId(2)));
}

#[test]
fn queries_without_a_nav_mesh_find_nothing() {
    let world = NavigationWorld2D::new();

    assert!(world.find_path(START, GOAL, NavAgentTypeId(0)).is_empty());
    assert!(world.find_path_async(START, GOAL, NavAgentTypeId(0)).wait().is_empty());
    assert_eq!(world.sample_position(START, 1.0, NavAgentTypeId(0)), None);
    assert_eq!(world.raycast(START, GOAL, NavAgentTypeId(0)), None);
    assert!(!world.is_reachable(START, GOAL, NavAgentTypeId(0)));
}

#[test]
fn async_paths_match_sync_paths_and_are_taken_once() {
    let mut world = NavigationWorld2D::new();
    world.load_nav_mesh(NavAgentTypeId(0), two_squares(0));
    let expected = world.find_path(START, GOAL, NavAgentTypeId(0));
    assert!(!expected.is_empty());

    assert_eq!(world.find_path_async(START, GOAL, NavAgentTypeId(0)).wait(), expected);

    let mut handle = world.find_path_async(START, GOAL, NavAgentTypeId(0));
    let path = loop {
        if let Some(path) = handle.try_take() {
            break path;
        }
        std::thread::yield_now();
    };
    assert_eq!(path, expected);
    assert!(!handle.is_complete());
    assert_eq!(handle.try_take(), None);
}

#[test]
fn async_paths_share_a_few_worker_threads() {
    let mut world = NavigationWorld2D::new();
    world.load_nav_mesh(NavAgentTypeId(0), two_squares(0));
    let expected = world.find_path(START, GOAL, NavAgentTypeId(0));

    let handles: Vec<PathHandle2D> = (0..16)
        .map(|_| world.find_path_async(START, GOAL, NavAgentTypeId(0)))
        .collect();
    let workers = world.path_workers.worker_count();
    assert!(
        (1..=MAX_PATH_WORKERS).contains(&workers),
        "{workers} threads for 16 queries"
    );
    for handle in handles {
        assert_eq!(handle.wait(), expected);
    }
}

#[test]
fn ready_handles_hold_their_path() {
    let mut handle = PathHandle2D::ready(NavPath2D::from_waypoints(vec![START, GOAL], GOAL));

    assert!(handle.is_complete());
    assert_eq!(handle.try_take().map(|path| path.waypoints().len()), Some(2));
    assert!(!handle.is_complete());
    assert!(PathHandle2D::ready_empty().wait().is_empty());
}

#[test]
fn synced_area_costs_reach_loaded_and_later_nav_meshes() {
    let mut world = NavigationWorld2D::new();
    world.load_nav_mesh(NavAgentTypeId(5), two_squares(5));
    let mut costs = NavAreaCosts::default();
    costs.set(NavAgentTypeId(5), NavAreaId(3), 0.0);

    world.sync_area_costs(&costs);
    assert!(world.find_path(START, GOAL, NavAgentTypeId(5)).is_empty());

    world.load_nav_mesh(NavAgentTypeId(5), two_squares(5));
    world.load_nav_mesh(NavAgentTypeId(6), two_squares(6));
    assert_eq!(
        world.query(NavAgentTypeId(5)).map(|query| query.area_cost(3)),
        Some(0.0)
    );
    assert_eq!(
        world.query(NavAgentTypeId(6)).map(|query| query.area_cost(3)),
        Some(1.0)
    );
    assert!(!world.is_reachable(START, GOAL, NavAgentTypeId(5)));
    assert!(world.is_reachable(START, GOAL, NavAgentTypeId(6)));
}

#[test]
fn nav_mesh_stats_report_loaded_and_carved_meshes() {
    let mut world = NavigationWorld2D::new();
    assert_eq!(world.nav_mesh_stats(NavAgentTypeId(0)), None);

    world.load_nav_mesh(NavAgentTypeId(0), two_squares(0));
    let stats = world.nav_mesh_stats(NavAgentTypeId(0)).expect("stats for loaded mesh");
    assert_eq!(stats.vertex_count, 6);
    assert_eq!(stats.polygon_count, 2);
    assert!(stats.estimated_bytes > 0);
    assert_eq!(stats.bounds_min, Vec2::ZERO);
    assert_eq!(stats.bounds_max, Vec2::new(2.0, 1.0));

    let hole = vec![
        Vec2::new(0.4, 0.2),
        Vec2::new(0.6, 0.2),
        Vec2::new(0.6, 0.8),
        Vec2::new(0.4, 0.8),
    ];
    world.recarve(NavAgentTypeId(0), &[hole]);
    let carved = world.nav_mesh_stats(NavAgentTypeId(0)).expect("stats for carved mesh");
    assert!(carved.polygon_count > stats.polygon_count);
    assert!(carved.estimated_bytes > stats.estimated_bytes);

    world.unload_nav_mesh(NavAgentTypeId(0));
    assert_eq!(world.nav_mesh_stats(NavAgentTypeId(0)), None);
}
