//! Dynamic obstacle-carving tests. Drive [`nav_mesh_obstacle_system_3d`]
//! through the App schedule, observe how moving / removing
//! `NavMeshObstacle3D` entities affects the carved variant.

use acacia_app::App;
use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::{FixedTimestep, Transform3D, WorldTransform3D};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{NavBvh, NavigationWorld3D, ObstacleShape3D};
use acacia_navigation3d::{NavMeshObstacle3D, NavigationPlugin3D};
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

fn spawn_obstacle(app: &mut App, pos: Vec3, obstacle: NavMeshObstacle3D) -> acacia_core::Entity {
    let entity = app.world.spawn();
    let local = Transform3D::identity().with_local_position(pos.to_script());
    let global = acacia_ecs::engine::world_transform_3d(pos, Quat::IDENTITY, Vec3::ONE);
    app.world.insert(entity, local);
    app.world.insert(entity, global);
    app.world.insert(entity, obstacle);
    entity
}

fn move_obstacle(app: &mut App, entity: acacia_core::Entity, new_pos: Vec3) {
    if let Some(mut local) = app.world.get_component_mut::<Transform3D>(entity) {
        local.set_local_position(new_pos.to_script());
    }
    if let Some(mut global) = app.world.get_component_mut::<WorldTransform3D>(entity) {
        *global =
            acacia_ecs::engine::world_transform_3d(new_pos, global.rotation().to_glam(), global.scale().to_glam());
    }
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

fn box_obstacle(half: f32, threshold: f32) -> NavMeshObstacle3D {
    NavMeshObstacle3D::default()
        .with_shape(ObstacleShape3D::box_shape(Vector3::new(half, 1.0, half)))
        .unwrap()
        .with_carve(true)
        .with_carve_move_threshold(threshold)
        .unwrap()
}

#[test]
fn obstacle_spawn_triggers_carving_on_first_tick() {
    let mut app = make_test_app();
    let _obstacle_entity = spawn_obstacle(&mut app, Vec3::new(5.0, 0.0, 5.0), box_obstacle(1.0, 0.1));

    {
        let nav = app.world.resource::<NavigationWorld3D>();
        assert!(
            !acacia_navigation3d::engine::is_carved(&nav, NavAgentTypeId::new(0)),
            "freshly-spawned obstacle should not carve before the system runs"
        );
    }

    tick(&mut app, 1);

    let nav = app.world.resource::<NavigationWorld3D>();
    assert!(
        acacia_navigation3d::engine::is_carved(&nav, NavAgentTypeId::new(0)),
        "obstacle spawn must trigger carving on the first system tick"
    );
}

#[test]
fn obstacle_moving_within_threshold_does_not_recarve() {
    let mut app = make_test_app();
    let entity = spawn_obstacle(&mut app, Vec3::new(5.0, 0.0, 5.0), box_obstacle(1.0, 0.5));

    // Initial tick installs the carved variant.
    tick(&mut app, 1);
    let initial_poly_count = {
        let nav = app.world.resource::<NavigationWorld3D>();
        assert!(acacia_navigation3d::engine::is_carved(&nav, NavAgentTypeId::new(0)));
        acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh()
            .polygons()
            .len()
    };

    // Move by 0.1 m -- well below threshold 0.5. The system should not
    // re-carve; the navmesh polygon count should match.
    move_obstacle(&mut app, entity, Vec3::new(5.1, 0.0, 5.0));
    tick(&mut app, 1);
    let after_small_move = {
        let nav = app.world.resource::<NavigationWorld3D>();
        assert!(
            acacia_navigation3d::engine::is_carved(&nav, NavAgentTypeId::new(0)),
            "carved variant must survive a no-op tick"
        );
        acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh()
            .polygons()
            .len()
    };
    assert_eq!(
        initial_poly_count, after_small_move,
        "sub-threshold movement must not change the carved polygon count"
    );
}

#[test]
fn obstacle_moving_past_threshold_recarves() {
    let mut app = make_test_app();
    let entity = spawn_obstacle(&mut app, Vec3::new(5.0, 0.0, 5.0), box_obstacle(1.0, 0.1));

    // Initial carve.
    tick(&mut app, 1);
    let initial_hit = {
        let nav = app.world.resource::<NavigationWorld3D>();
        nav.sample_position(Vector3::new(5.0, 0.0, 5.0), 5.0, NavAgentTypeId::new(0))
            .expect("sample on initial carve")
    };

    // Move past threshold to a new region.
    move_obstacle(&mut app, entity, Vec3::new(2.0, 0.0, 2.0));
    tick(&mut app, 1);
    let moved_hit = {
        let nav = app.world.resource::<NavigationWorld3D>();
        nav.sample_position(Vector3::new(5.0, 0.0, 5.0), 5.0, NavAgentTypeId::new(0))
            .expect("sample after move")
    };

    // After the obstacle has left (5,5) the nearest-polygon snap to that
    // point should land much closer to (5,5) than before -- the carved
    // hole is no longer near (5,5).
    let initial_dist = (initial_hit.position.to_glam() - Vec3::new(5.0, 0.0, 5.0)).length();
    let moved_dist = (moved_hit.position.to_glam() - Vec3::new(5.0, 0.0, 5.0)).length();
    assert!(
        moved_dist < initial_dist,
        "after the obstacle moves away from (5,5), the nearest navmesh point should be closer ({} -> {})",
        initial_dist,
        moved_dist
    );
}

#[test]
fn removing_all_obstacles_clears_carved_variant() {
    let mut app = make_test_app();
    let entity = spawn_obstacle(&mut app, Vec3::new(5.0, 0.0, 5.0), box_obstacle(1.0, 0.1));
    tick(&mut app, 1);
    assert!(acacia_navigation3d::engine::is_carved(
        &app.world.resource::<NavigationWorld3D>(),
        NavAgentTypeId::new(0)
    ));

    // Despawn the obstacle entity. The next tick should drop the carved
    // variant because no carving obstacles remain.
    app.world.despawn(entity);
    tick(&mut app, 1);
    assert!(
        !acacia_navigation3d::engine::is_carved(&app.world.resource::<NavigationWorld3D>(), NavAgentTypeId::new(0)),
        "carved variant must clear when the last obstacle disappears"
    );
}

#[test]
fn carve_false_obstacle_does_not_carve_nav_mesh() {
    let mut app = make_test_app();
    let _obstacle_entity = spawn_obstacle(
        &mut app,
        Vec3::new(5.0, 0.0, 5.0),
        NavMeshObstacle3D::default()
            .with_shape(ObstacleShape3D::box_shape(Vector3::new(1.0, 1.0, 1.0)))
            .unwrap()
            .with_carve(false)
            .with_carve_move_threshold(0.1)
            .unwrap(),
    );
    tick(&mut app, 5);
    assert!(
        !acacia_navigation3d::engine::is_carved(&app.world.resource::<NavigationWorld3D>(), NavAgentTypeId::new(0)),
        "carve=false obstacles must not install a carved variant"
    );
}
