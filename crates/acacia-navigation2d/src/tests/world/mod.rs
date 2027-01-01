use super::*;
use acacia_core::engine::ToScript;
use acacia_navigation::area::NavAreaId;

/// Squares at `[0, 1]²` and `[1, 2] x [0, 1]`, the second with area 3.
fn two_squares(agent_type_id: u32) -> NavMesh2D {
    let square = |min: Vec2| vec![min, min + Vec2::X, min + Vec2::ONE, min + Vec2::Y];
    NavMesh2D::from_convex_polygons(
        NavAgentTypeId::new(agent_type_id),
        &[(square(Vec2::ZERO), 0), (square(Vec2::X), 3)],
    )
    .expect("the test mesh is valid")
}

const START: Vec2 = Vec2::new(0.5, 0.5);
const GOAL: Vec2 = Vec2::new(1.5, 0.5);

#[test]
fn loads_and_unloads_bump_the_generation() {
    let mut world = NavigationWorld2D::new();
    assert_eq!(world.nav_mesh_generation(NavAgentTypeId::new(3)), 0);

    world.load_nav_mesh(NavAgentTypeId::new(3), two_squares(3));
    world.load_nav_mesh(NavAgentTypeId::new(1), two_squares(1));
    assert_eq!(world.nav_mesh_generation(NavAgentTypeId::new(3)), 1);
    assert_eq!(
        world.loaded_agent_types(),
        vec![NavAgentTypeId::new(1), NavAgentTypeId::new(3)]
    );

    world.load_nav_mesh(NavAgentTypeId::new(3), two_squares(3));
    assert_eq!(world.nav_mesh_generation(NavAgentTypeId::new(3)), 2);

    world.unload_nav_mesh(NavAgentTypeId::new(3));
    assert_eq!(world.nav_mesh_generation(NavAgentTypeId::new(3)), 3);
    assert!(world.query(NavAgentTypeId::new(3)).is_none());
    assert_eq!(world.loaded_agent_types(), vec![NavAgentTypeId::new(1)]);
    assert_eq!(world.nav_mesh_generation(NavAgentTypeId::new(1)), 1);
}

#[test]
fn queries_answer_through_the_agent_type_nav_mesh() {
    let mut world = NavigationWorld2D::new();
    world.load_nav_mesh(NavAgentTypeId::new(2), two_squares(2));
    let query = world.query(NavAgentTypeId::new(2)).expect("loaded");

    assert_eq!(
        world.find_path(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(2)),
        query.find_path(START, GOAL)
    );
    assert_eq!(
        world.sample_position(Vector2::new(0.5, -0.5), 1.0, NavAgentTypeId::new(2)),
        query.sample_position(Vec2::new(0.5, -0.5), 1.0)
    );
    assert_eq!(
        world.raycast(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(2)),
        None,
        "a ray that reaches its end on the navmesh leaves it nowhere"
    );
    let outside = Vec2::new(0.5, 3.0);
    let hit = world.raycast(START.to_script(), outside.to_script(), NavAgentTypeId::new(2));
    assert_eq!(hit, query.raycast(START, outside));
    assert_eq!(hit.expect("the ray leaves the navmesh").reason, NavRaycastReason::Edge);
    assert!(world.is_reachable(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(2)));
}

#[test]
fn queries_without_a_nav_mesh_find_nothing() {
    let world = NavigationWorld2D::new();

    assert!(
        world
            .find_path(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(0))
            .is_empty()
    );
    assert!(
        world
            .find_path_async(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(0))
            .wait()
            .is_empty()
    );
    assert_eq!(
        world.sample_position(START.to_script(), 1.0, NavAgentTypeId::new(0)),
        None
    );
    let hit = world
        .raycast(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(0))
        .expect("nothing is walkable without a navmesh");
    assert_eq!(hit.reason, NavRaycastReason::NoNavMesh);
    assert_eq!((hit.point, hit.distance), (START.to_script(), 0.0));
    assert!(!world.is_reachable(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(0)));
}

#[test]
fn async_paths_match_sync_paths_and_are_taken_once() {
    let mut world = NavigationWorld2D::new();
    world.load_nav_mesh(NavAgentTypeId::new(0), two_squares(0));
    let expected = world.find_path(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(0));
    assert!(!expected.is_empty());

    assert_eq!(
        world
            .find_path_async(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(0))
            .wait(),
        expected
    );

    let mut handle = world.find_path_async(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(0));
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
    world.load_nav_mesh(NavAgentTypeId::new(0), two_squares(0));
    let expected = world.find_path(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(0));

    let handles: Vec<PathHandle2D> = (0..16)
        .map(|_| world.find_path_async(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(0)))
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
    let mut handle = PathHandle2D::ready(acacia_navigation::engine::nav_path_from_waypoints(
        vec![START.to_script(), GOAL.to_script()],
        GOAL.to_script(),
    ));

    assert!(handle.is_complete());
    assert_eq!(handle.try_take().map(|path| path.waypoints().len()), Some(2));
    assert!(!handle.is_complete());
    assert!(PathHandle2D::ready_empty().wait().is_empty());
}

#[test]
fn synced_area_costs_reach_loaded_and_later_nav_meshes() {
    let mut world = NavigationWorld2D::new();
    world.load_nav_mesh(NavAgentTypeId::new(5), two_squares(5));
    let mut costs = NavAreaCosts::default();
    costs
        .set(NavAgentTypeId::new(5), NavAreaId::new(3).unwrap(), 0.0)
        .unwrap();

    world.sync_area_costs(&costs);
    assert!(
        world
            .find_path(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(5))
            .is_empty()
    );

    world.load_nav_mesh(NavAgentTypeId::new(5), two_squares(5));
    world.load_nav_mesh(NavAgentTypeId::new(6), two_squares(6));
    assert_eq!(
        world.query(NavAgentTypeId::new(5)).map(|query| query.area_cost(3)),
        Some(0.0)
    );
    assert_eq!(
        world.query(NavAgentTypeId::new(6)).map(|query| query.area_cost(3)),
        Some(1.0)
    );
    assert!(!world.is_reachable(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(5)));
    assert!(world.is_reachable(START.to_script(), GOAL.to_script(), NavAgentTypeId::new(6)));
}

#[test]
fn nav_mesh_stats_report_loaded_and_carved_meshes() {
    let mut world = NavigationWorld2D::new();
    assert_eq!(world.nav_mesh_stats(NavAgentTypeId::new(0)), None);

    world.load_nav_mesh(NavAgentTypeId::new(0), two_squares(0));
    let stats = world
        .nav_mesh_stats(NavAgentTypeId::new(0))
        .expect("stats for loaded mesh");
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
    world.recarve(NavAgentTypeId::new(0), &[hole]);
    let carved = world
        .nav_mesh_stats(NavAgentTypeId::new(0))
        .expect("stats for carved mesh");
    assert!(carved.polygon_count > stats.polygon_count);
    assert!(carved.estimated_bytes > stats.estimated_bytes);

    world.unload_nav_mesh(NavAgentTypeId::new(0));
    assert_eq!(world.nav_mesh_stats(NavAgentTypeId::new(0)), None);
}

fn capture_warnings(run: impl FnOnce()) -> Vec<String> {
    use std::cell::RefCell;

    thread_local! {
        static WARNINGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    struct WarnCollector;

    impl tracing::Subscriber for WarnCollector {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            if *event.metadata().level() != tracing::Level::WARN {
                return;
            }
            struct Message(String);
            impl tracing::field::Visit for Message {
                fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                    if field.name() == "message" {
                        self.0 = format!("{value:?}");
                    }
                }
            }
            let mut message = Message(String::new());
            event.record(&mut message);
            WARNINGS.with_borrow_mut(|logged| logged.push(message.0));
        }

        fn enter(&self, _: &tracing::span::Id) {}

        fn exit(&self, _: &tracing::span::Id) {}
    }

    WARNINGS.with_borrow_mut(Vec::clear);
    acacia_tracing_test_support::with_subscriber(WarnCollector, run);
    WARNINGS.with_borrow_mut(std::mem::take)
}

fn box_hole(min_x: f32, max_x: f32) -> Vec<Vec2> {
    vec![
        Vec2::new(min_x, 0.2),
        Vec2::new(max_x, 0.2),
        Vec2::new(max_x, 0.8),
        Vec2::new(min_x, 0.8),
    ]
}

#[test]
fn refused_carve_warns_once_and_skips_unchanged_footprints_until_changed_or_cleared() {
    let agent = NavAgentTypeId::new(0);
    let mut world = NavigationWorld2D::new();
    world.load_nav_mesh(agent, two_squares(0));
    let hole_a = vec![box_hole(0.3, 0.5)];
    let hole_b = vec![box_hole(0.5, 0.7)];
    let mut attempts = 0_usize;

    let warnings = capture_warnings(|| {
        for _ in 0..4 {
            world.recarve_with(agent, &hole_a, |_, _, _| {
                attempts += 1;
                Err(BakeError2D::InvalidPolygon { index: 0 })
            });
        }
    });
    assert_eq!(attempts, 1, "unchanged refused footprints must not be retried");
    assert_eq!(warnings.len(), 1, "refused carve should warn once: {warnings:?}");
    assert_eq!(
        world.nav_mesh_generation(agent),
        1,
        "refused carve must not bump generation"
    );
    assert_eq!(world.nav_mesh_stats(agent).unwrap().polygon_count, 2);

    // Clearing when no carve succeeded drops the failed cache without bumping generation.
    world.clear_carved(agent);
    assert_eq!(world.nav_mesh_generation(agent), 1);

    // Retrying the same footprints after clear attempts carving again.
    let warnings = capture_warnings(|| {
        world.recarve_with(agent, &hole_a, |_, _, _| {
            attempts += 1;
            Err(BakeError2D::InvalidPolygon { index: 1 })
        });
    });
    assert_eq!(attempts, 2);
    assert_eq!(warnings.len(), 1);

    // Changing footprints retries and clears the failed cache when carving succeeds.
    world.recarve_with(agent, &hole_b, |id, polys, max_verts| {
        attempts += 1;
        crate::bake_mesh::build_mesh(id, polys, max_verts)
    });
    assert_eq!(attempts, 3);
    assert_eq!(world.nav_mesh_generation(agent), 2);
    assert!(world.nav_mesh_stats(agent).unwrap().polygon_count > 2);

    // After hole_b succeeded, failing on hole_a leaves hole_b active without bumping generation.
    let warnings = capture_warnings(|| {
        for _ in 0..3 {
            world.recarve_with(agent, &hole_a, |_, _, _| {
                attempts += 1;
                Err(BakeError2D::InvalidPolygon { index: 2 })
            });
        }
    });
    assert_eq!(attempts, 4);
    assert_eq!(warnings.len(), 1);
    assert_eq!(world.nav_mesh_generation(agent), 2);

    // Returning to already-active hole_b keeps it without rebuilding and clears failed hole_a.
    world.recarve_with(agent, &hole_b, |_, _, _| {
        attempts += 1;
        Err(BakeError2D::InvalidPolygon { index: 99 })
    });
    assert_eq!(attempts, 4);
    assert_eq!(world.nav_mesh_generation(agent), 2);

    // Now retrying hole_a attempts carving again because returning to hole_b cleared the failure.
    let warnings = capture_warnings(|| {
        world.recarve_with(agent, &hole_a, |_, _, _| {
            attempts += 1;
            Err(BakeError2D::InvalidPolygon { index: 3 })
        });
    });
    assert_eq!(attempts, 5);
    assert_eq!(warnings.len(), 1);

    // Reloading the base mesh drops the failed cache so hole_a is retried against the new base.
    world.load_nav_mesh(agent, two_squares(0));
    assert_eq!(world.nav_mesh_generation(agent), 3);
    let warnings = capture_warnings(|| {
        world.recarve_with(agent, &hole_a, |_, _, _| {
            attempts += 1;
            Err(BakeError2D::InvalidPolygon { index: 4 })
        });
    });
    assert_eq!(attempts, 6);
    assert_eq!(warnings.len(), 1);

    // Unloading removes the failed cache entry cleanly.
    world.unload_nav_mesh(agent);
    assert!(world.failed_carve_footprints.is_empty());
}

#[test]
fn footprints_equality_handles_nan_and_shape_differences() {
    let agent = NavAgentTypeId::new(0);
    let mut world = NavigationWorld2D::new();
    world.load_nav_mesh(agent, two_squares(0));
    let nan_footprint = vec![vec![Vec2::NAN, Vec2::X, Vec2::Y]];
    let mut attempts = 0_usize;
    let warnings = capture_warnings(|| {
        for _ in 0..3 {
            world.recarve_with(agent, &nan_footprint, |_, _, _| {
                attempts += 1;
                Err(BakeError2D::InvalidPolygon { index: 0 })
            });
        }
    });
    assert_eq!(attempts, 1);
    assert_eq!(warnings.len(), 1);

    assert!(coord_eq(1.0, 1.0));
    assert!(!coord_eq(1.0, 2.0));
    assert!(coord_eq(f32::NAN, f32::NAN));
    assert!(!coord_eq(f32::NAN, 1.0));
    assert!(!coord_eq(1.0, f32::NAN));

    let a = vec![vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 4.0)]];
    let diff_x = vec![vec![Vec2::new(1.0, 2.0), Vec2::new(4.0, 4.0)]];
    let diff_y = vec![vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 5.0)]];
    let shorter_inner = vec![vec![Vec2::new(1.0, 2.0)]];
    let two_polys = vec![vec![Vec2::new(1.0, 2.0)], vec![Vec2::new(3.0, 4.0)]];
    assert!(footprints_equal(&a, &a));
    assert!(!footprints_equal(&a, &diff_x));
    assert!(!footprints_equal(&a, &diff_y));
    assert!(!footprints_equal(&a, &shorter_inner));
    assert!(!footprints_equal(&a, &two_polys));
}
