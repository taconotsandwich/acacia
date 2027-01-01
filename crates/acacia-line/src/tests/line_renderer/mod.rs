use super::*;

#[test]
fn component_name_matches_3d_public_api() {
    assert_eq!(LineRenderer::name(), "LineRenderer");
}

#[test]
fn rebuild_ribbon_builds_points_and_clears_dirty() {
    let mut line = LineRenderer::default();
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X, Vector3::new(2.0, 0.0, 0.0)])
        .unwrap();
    line.start_width = 0.5;
    line.end_width = 1.0;

    assert!(line.rebuild_ribbon(None));

    assert!(!line.state.dirty);
    assert_eq!(line.state.ribbon.vertex_count(), 12);
    let points = line.state.ribbon.points();
    assert_eq!(points.len(), 3);
    let widths: Vec<f32> = points.iter().map(|point| point.width).collect();
    assert_eq!(widths, [0.5, 0.75, 1.0]);
}

#[test]
fn a_line_blends_the_linear_light_of_its_srgb_colors() {
    let mut line = LineRenderer::default()
        .with_start_color(acacia_core::Color::new(1.0, 0.5, 0.25, 1.0))
        .with_end_color(acacia_core::Color::new(0.0, 0.0, 0.0, 0.5));
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X, (Vec3::X * 2.0).to_script()])
        .unwrap();

    assert!(line.rebuild_ribbon(None));

    let colors: Vec<_> = line
        .state
        .ribbon
        .points()
        .iter()
        .map(|point| glam::Vec4::from_array(point.color))
        .collect();
    let start = glam::Vec4::new(1.0, 0.214_041_14, 0.050_876_09, 1.0);
    let end = glam::Vec4::new(0.0, 0.0, 0.0, 0.5);
    for (color, light) in colors.iter().zip([start, (start + end) / 2.0, end]) {
        assert!(color.abs_diff_eq(light, 1e-6), "{colors:?}");
    }
}

#[test]
fn rebuild_ribbon_skips_when_clean() {
    let mut line = LineRenderer::default();
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X]).unwrap();

    assert!(line.rebuild_ribbon(None));
    let revision = line.state.ribbon.revision();

    assert!(!line.rebuild_ribbon(None));
    assert_eq!(line.state.ribbon.revision(), revision);
}

#[test]
fn rebuild_ribbon_refreshes_after_direct_public_field_edit() {
    let mut line = LineRenderer::default();
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X]).unwrap();
    assert!(line.rebuild_ribbon(None));
    let first_revision = line.state.ribbon.revision();

    line.start_width = 3.0;
    line.end_width = 3.0;

    assert!(line.rebuild_ribbon(None));

    assert_ne!(line.state.ribbon.revision(), first_revision);
    let points = line.state.ribbon.points();
    assert!(
        points.iter().all(|point| point.width == 3.0),
        "expected direct width edit to rebuild a wider ribbon, got {points:?}"
    );
}

#[test]
fn rebuild_ribbon_clears_points_for_too_few_points() {
    let mut line = LineRenderer::default();
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X]).unwrap();
    assert!(line.rebuild_ribbon(None));

    line.set_point_count(1);
    assert!(line.rebuild_ribbon(None));

    assert!(!line.state.dirty);
    assert!(line.state.ribbon.is_empty());
    assert_eq!(line.state.ribbon.vertex_count(), 0);
}

#[test]
fn rebuild_ribbon_transforms_local_points() {
    let mut line = LineRenderer {
        use_world_space: false,
        ..Default::default()
    };
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X]).unwrap();
    let transform =
        acacia_ecs::engine::world_transform_3d(Vec3::new(10.0, 0.0, 0.0), glam::Quat::IDENTITY, glam::Vec3::ONE);

    assert!(line.rebuild_ribbon(Some(&transform)));

    let points = line.state.ribbon.points();
    assert_eq!(points[0].position, [10.0, 0.0, 0.0]);
    assert_eq!(points[1].position, [11.0, 0.0, 0.0]);
}

#[test]
fn rebuild_ribbon_refreshes_local_points_when_transform_changes() {
    let mut line = LineRenderer {
        use_world_space: false,
        ..Default::default()
    };
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X]).unwrap();
    let first_transform = acacia_ecs::engine::world_transform_3d(Vec3::ZERO, glam::Quat::IDENTITY, glam::Vec3::ONE);
    let second_transform =
        acacia_ecs::engine::world_transform_3d(Vec3::new(10.0, 0.0, 0.0), glam::Quat::IDENTITY, glam::Vec3::ONE);

    assert!(line.rebuild_ribbon(Some(&first_transform)));
    let first_revision = line.state.ribbon.revision();

    assert!(line.rebuild_ribbon(Some(&second_transform)));

    assert_ne!(line.state.ribbon.revision(), first_revision);
    let points = line.state.ribbon.points();
    assert_eq!(points[0].position, [10.0, 0.0, 0.0]);
}

#[test]
fn rebuild_ribbon_uses_transformed_z_axis_for_transform_z_alignment() {
    let mut line = LineRenderer {
        alignment: LineAlignment::TransformZ,
        ..Default::default()
    };
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X]).unwrap();
    let transform = acacia_ecs::engine::world_transform_3d(
        glam::Vec3::ZERO,
        glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        glam::Vec3::ONE,
    );

    assert!(line.rebuild_ribbon(Some(&transform)));

    let params = line.state.ribbon.params();
    assert!(
        Vec3::from(params.transform_z).abs_diff_eq(Vec3::NEG_Y, 1.0e-6),
        "expected the transform's Z axis to turn the ribbon, got {params:?}"
    );

    assert!(line.rebuild_ribbon(None));
    assert_eq!(line.state.ribbon.params().transform_z, [0.0, 0.0, 1.0]);
}

#[test]
fn rebuild_ribbon_refreshes_transform_z_world_space_when_transform_changes() {
    let mut line = LineRenderer {
        alignment: LineAlignment::TransformZ,
        use_world_space: true,
        ..Default::default()
    };
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X]).unwrap();
    let first_transform = WorldTransform3D::default();
    let second_transform = acacia_ecs::engine::world_transform_3d(
        glam::Vec3::ZERO,
        glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        glam::Vec3::ONE,
    );

    assert!(line.rebuild_ribbon(Some(&first_transform)));
    let first_revision = line.state.ribbon.revision();

    assert!(line.rebuild_ribbon(Some(&second_transform)));

    assert_ne!(line.state.ribbon.revision(), first_revision);
}

#[test]
fn rebuild_ribbon_closes_loop() {
    let mut line = LineRenderer {
        loop_line: true,
        ..Default::default()
    };
    line.set_positions(&[Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y])
        .unwrap();

    assert!(line.rebuild_ribbon(None));

    assert_eq!(line.state.ribbon.vertex_count(), 18);
}

#[test]
fn rebuild_ribbon_honors_rounded_corners_and_caps() {
    let mut line = LineRenderer {
        corner_vertices: 2,
        end_cap_vertices: 2,
        ..Default::default()
    };
    line.set_positions(&[-Vector3::UNIT_X, Vector3::ZERO, Vector3::UNIT_Y])
        .unwrap();

    assert!(line.rebuild_ribbon(None));

    assert_eq!(line.state.ribbon.vertex_count(), 48);
}

#[test]
fn rebuild_ribbon_refreshes_after_rounding_edit() {
    let mut line = LineRenderer::default();
    line.set_positions(&[-Vector3::UNIT_X, Vector3::ZERO, Vector3::UNIT_Y])
        .unwrap();
    assert!(line.rebuild_ribbon(None));
    let revision = line.state.ribbon.revision();

    line.corner_vertices = 1;

    assert!(line.rebuild_ribbon(None));
    assert_ne!(line.state.ribbon.revision(), revision);
}

#[test]
fn error_codes_are_the_places_of_the_csharp_enum() {
    use crate::types::LineRendererError;
    let errors = [
        LineRendererError::InvalidWidth,
        LineRendererError::InvalidTime,
        LineRendererError::InvalidVertexDistance,
        LineRendererError::InvalidColor,
        LineRendererError::NonFinitePosition { index: 3 },
        LineRendererError::PointOutOfBounds {
            index: 4,
            point_count: 4,
        },
    ];
    assert_eq!(errors.map(crate::engine::line_renderer_error_code), [0, 1, 2, 3, 4, 5]);
}
