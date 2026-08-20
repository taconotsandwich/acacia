use super::*;

#[test]
fn component_name_matches_3d_public_api() {
    assert_eq!(LineRendererData::name(), "LineRenderer3D");
}

#[test]
fn rebuild_mesh_generates_cache_and_clears_dirty() {
    let mut line = LineRendererData::default();
    assert!(line.enabled);
    line.set_positions(&[Vec3::ZERO, Vec3::X, Vec3::new(2.0, 0.0, 0.0)]);
    line.start_width = 0.5;
    line.end_width = 1.0;

    assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));

    assert!(!line.dirty);
    assert_eq!(line.mesh.vertices.len(), 6);
    assert_eq!(line.mesh.indices.len(), 12);
    assert_eq!(line.mesh.generation, 1);
}

#[test]
fn rebuild_mesh_skips_when_clean() {
    let mut line = LineRendererData::default();
    line.set_positions(&[Vec3::ZERO, Vec3::X]);

    assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));
    let generation = line.mesh.generation;

    assert!(!line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));
    assert_eq!(line.mesh.generation, generation);
}

#[test]
fn rebuild_mesh_refreshes_after_direct_public_field_edit() {
    let mut line = LineRendererData::default();
    line.set_positions(&[Vec3::ZERO, Vec3::X]);
    assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));
    let first_generation = line.mesh.generation;
    let first_width = Vec3::from(line.mesh.vertices[0].position)
        .distance(Vec3::from(line.mesh.vertices[1].position));

    line.start_width = 3.0;
    line.end_width = 3.0;

    assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));

    assert_eq!(line.mesh.generation, first_generation + 1);
    let second_width = Vec3::from(line.mesh.vertices[0].position)
        .distance(Vec3::from(line.mesh.vertices[1].position));
    assert!(
        second_width > first_width,
        "expected direct width edit to rebuild wider mesh"
    );
}

#[test]
fn rebuild_mesh_clears_cache_for_too_few_points() {
    let mut line = LineRendererData::default();
    line.set_positions(&[Vec3::ZERO, Vec3::X]);
    assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));

    line.set_point_count(1);
    assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));

    assert!(!line.dirty);
    assert!(line.mesh.vertices.is_empty());
    assert!(line.mesh.indices.is_empty());
}

#[test]
fn rebuild_mesh_transforms_local_points() {
    let mut line = LineRendererData {
        use_world_space: false,
        ..Default::default()
    };
    line.set_positions(&[Vec3::ZERO, Vec3::X]);
    let transform = GlobalTransform3D {
        position: Vec3::new(10.0, 0.0, 0.0),
        ..Default::default()
    };

    assert!(line.rebuild_mesh(Some(&transform), Vec3::new(0.0, 0.0, 5.0)));

    let first = Vec3::from(line.mesh.vertices[0].position);
    assert!(
        first.x >= 9.0,
        "expected transformed x near entity, got {first:?}"
    );
}

#[test]
fn rebuild_mesh_refreshes_local_points_when_transform_changes() {
    let mut line = LineRendererData {
        use_world_space: false,
        ..Default::default()
    };
    line.set_positions(&[Vec3::ZERO, Vec3::X]);
    let first_transform = GlobalTransform3D {
        position: Vec3::ZERO,
        ..Default::default()
    };
    let second_transform = GlobalTransform3D {
        position: Vec3::new(10.0, 0.0, 0.0),
        ..Default::default()
    };

    assert!(line.rebuild_mesh(Some(&first_transform), Vec3::new(0.0, 0.0, 5.0)));
    let first_generation = line.mesh.generation;

    assert!(line.rebuild_mesh(Some(&second_transform), Vec3::new(0.0, 0.0, 5.0)));

    assert_eq!(line.mesh.generation, first_generation + 1);
    let first = Vec3::from(line.mesh.vertices[0].position);
    assert!(
        first.x >= 9.0,
        "expected transformed x near entity, got {first:?}"
    );
}

#[test]
fn rebuild_mesh_refreshes_when_camera_position_changes() {
    let mut line = LineRendererData::default();
    line.set_positions(&[Vec3::ZERO, Vec3::X]);

    assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));
    let first_generation = line.mesh.generation;

    assert!(line.rebuild_mesh(None, Vec3::new(0.0, 5.0, 0.0)));

    assert_eq!(line.mesh.generation, first_generation + 1);
}

#[test]
fn rebuild_mesh_uses_transformed_z_axis_for_transform_z_alignment() {
    let mut line = LineRendererData {
        alignment: LineAlignment::TransformZ,
        ..Default::default()
    };
    line.set_positions(&[Vec3::ZERO, Vec3::X]);
    let transform = GlobalTransform3D {
        rotation: glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        ..Default::default()
    };

    assert!(line.rebuild_mesh(Some(&transform), Vec3::new(0.0, 0.0, 5.0)));

    let first = Vec3::from(line.mesh.vertices[0].position);
    assert!(
        first.z.abs() > 0.0,
        "expected transformed local z to affect ribbon offset, got {first:?}"
    );
}

#[test]
fn rebuild_mesh_refreshes_transform_z_world_space_when_transform_changes() {
    let mut line = LineRendererData {
        alignment: LineAlignment::TransformZ,
        use_world_space: true,
        ..Default::default()
    };
    line.set_positions(&[Vec3::ZERO, Vec3::X]);
    let first_transform = GlobalTransform3D::default();
    let second_transform = GlobalTransform3D {
        rotation: glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        ..Default::default()
    };

    assert!(line.rebuild_mesh(Some(&first_transform), Vec3::new(0.0, 0.0, 5.0)));
    let first_generation = line.mesh.generation;

    assert!(line.rebuild_mesh(Some(&second_transform), Vec3::new(0.0, 0.0, 5.0)));

    assert_eq!(line.mesh.generation, first_generation + 1);
}

#[test]
fn rebuild_mesh_closes_loop() {
    let mut line = LineRendererData {
        loop_line: true,
        ..Default::default()
    };
    line.set_positions(&[Vec3::ZERO, Vec3::X, Vec3::Y]);

    assert!(line.rebuild_mesh(None, Vec3::new(0.0, 0.0, 5.0)));

    assert_eq!(line.mesh.vertices.len(), 8);
    assert_eq!(line.mesh.indices.len(), 18);
}

#[test]
fn rebuild_mesh_honors_rounded_corners_and_caps() {
    let mut line = LineRendererData {
        corner_vertices: 2,
        end_cap_vertices: 2,
        ..Default::default()
    };
    line.set_positions(&[Vec3::NEG_X, Vec3::ZERO, Vec3::Y]);

    assert!(line.rebuild_mesh(None, Vec3::Z * 5.0));

    assert_eq!(line.mesh.vertices.len(), 22);
    assert_eq!(line.mesh.indices.len(), 48);
}

#[test]
fn rebuild_mesh_refreshes_after_rounding_edit() {
    let mut line = LineRendererData::default();
    line.set_positions(&[Vec3::NEG_X, Vec3::ZERO, Vec3::Y]);
    assert!(line.rebuild_mesh(None, Vec3::Z * 5.0));
    let generation = line.mesh.generation;

    line.corner_vertices = 1;

    assert!(line.rebuild_mesh(None, Vec3::Z * 5.0));
    assert_eq!(line.mesh.generation, generation + 1);
}
