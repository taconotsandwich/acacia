use super::*;
use acacia_core::engine::{ToGlam, ToScript};

/// A flat 10 m square at y = 0, facing up.
fn flat_quad() -> BakeSurface {
    BakeSurface {
        vertices: vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 10.0),
            Vector3::new(0.0, 0.0, 10.0),
        ],
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    }
}

/// Coarse cells, so baking [`flat_quad`] is quick.
fn quad_settings() -> NavMeshBakeSettings3D {
    NavMeshBakeSettings3D {
        cell_size: 1.0,
        cell_height: 0.2,
        min_region_area: 4,
        merge_region_area: 8,
        max_edge_length: 12.0,
        max_simplification_error: 1.3,
        max_verts_per_poly: 6,
        detail_sample_distance: 6.0,
        detail_sample_max_error: 1.0,
        bounds: None,
        two_sided_surfaces: false,
    }
}

#[test]
fn async_bakes_share_a_few_worker_threads_and_match_the_sync_bake() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(flat_quad());
    let (agent, settings) = (AgentType::default(), quad_settings());
    let expected = builder.bake(&agent, &settings).expect("the square bakes");
    assert!(!expected.polygons().is_empty());

    let handles: Vec<BakeHandle> = (0..8).map(|_| builder.bake_async(&agent, &settings)).collect();
    let workers = BAKE_WORKERS.worker_count();
    assert!(
        (1..=MAX_BAKE_WORKERS).contains(&workers),
        "{workers} threads for 8 bakes"
    );
    for handle in handles {
        let mesh = handle.wait().expect("an async bake of the square succeeds");
        assert_eq!(mesh.polygons().len(), expected.polygons().len());
    }
}

#[test]
fn an_async_bake_that_panics_answers_an_internal_error() {
    let mut builder =
        NavMeshBuilder3D::new().with_progress_callback(Box::new(|_| panic!("the progress observer failed")));
    builder.add_surface(flat_quad());
    let mut handle = builder.bake_async(&AgentType::default(), &quad_settings());
    let result = loop {
        if let Some(result) = handle.try_take() {
            break result;
        }
        std::thread::yield_now();
    };

    assert!(matches!(result, Err(BakeError3D::InternalError(_))), "{result:?}");
    assert!(!handle.is_complete(), "a result is taken once");
    assert!(handle.try_take().is_none());
}

#[test]
fn obstacle_helpers_stage_shapes_and_clear_every_input() {
    let mut builder = NavMeshBuilder3D::new().with_progress_callback(Box::new(|_| {}));
    builder.add_surface(BakeSurface::default());
    builder.add_obstacle_box(Vector3::new(1.0, 2.0, 3.0), Vector3::new(4.0, 5.0, 6.0), 0.5);
    builder.add_obstacle_cylinder(Vector3::new(7.0, 8.0, 9.0), 10.0, 11.0);
    builder.add_off_mesh_link(OffMeshLink::default());
    builder.add_area_modifier(BakeAreaModifier {
        area: NavAreaId(2),
        shape: AreaModifierShape::default(),
        transform_pos: Vector3::ZERO,
        transform_rot: Quaternion::IDENTITY,
    });

    assert!(matches!(
        builder.obstacles[0].shape,
        ObstacleShape3D::Box { half_extents } if half_extents.to_glam() == Vec3::new(4.0, 5.0, 6.0)
    ));
    assert_eq!(builder.obstacles[0].transform.0, Vector3::new(1.0, 2.0, 3.0));
    assert_eq!(builder.obstacles[0].transform.1, Quat::from_rotation_y(0.5).to_script());
    assert!(matches!(
        builder.obstacles[1].shape,
        ObstacleShape3D::Cylinder {
            radius: 11.0,
            height: 10.0
        }
    ));
    assert_eq!(
        builder.obstacles[1].transform,
        (Vector3::new(7.0, 8.0, 9.0), Quaternion::IDENTITY)
    );

    builder.clear();
    assert!(builder.surfaces.is_empty());
    assert!(builder.obstacles.is_empty());
    assert!(builder.off_mesh_links.is_empty());
    assert!(builder.area_modifiers.is_empty());
    assert!(builder.progress.is_some());
}

#[test]
fn bake_area_modifier_from_bounds_builds_axis_aligned_box() {
    let modifier = BakeAreaModifier::from_bounds(
        Vector3::new(2.0, -1.0, 4.0),
        Vector3::new(-2.0, 3.0, 10.0),
        NavAreaId(5),
    );
    assert_eq!(modifier.area, NavAreaId(5));
    assert_eq!(
        modifier.shape,
        AreaModifierShape::Box {
            half_extents: Vector3::new(2.0, 2.0, 3.0),
        }
    );
    assert_eq!(modifier.transform_pos, Vector3::new(0.0, 1.0, 7.0));
    assert_eq!(modifier.transform_rot, Quaternion::IDENTITY);
}
