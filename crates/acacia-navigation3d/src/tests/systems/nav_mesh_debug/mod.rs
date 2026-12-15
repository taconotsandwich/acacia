use super::*;

#[test]
fn fan_triangulate_quad_emits_two_triangles() {
    let vertices = vec![Vec3::ZERO, Vec3::X, Vec3::new(1.0, 0.0, 1.0), Vec3::Z];
    let mut output = Vec::new();
    fan_triangulate(&vertices, [1.0; 4], &mut output);
    assert_eq!(output.len(), 2);
}

#[test]
fn fan_triangulate_degenerate_emits_nothing() {
    let mut output = Vec::new();
    fan_triangulate(&[Vec3::ZERO, Vec3::ONE], [1.0; 4], &mut output);
    assert!(output.is_empty());
}

#[test]
fn polygon_fill_color_uses_requested_area() {
    let config = NavDebugConfig::default();
    let color = polygon_fill_color(&config, 3, NavDebugFlags::AREA_COLORS);
    assert!((color[1] - 0.8).abs() < 1e-4);
}

#[test]
fn polygon_fill_color_without_area_colors_uses_default() {
    let config = NavDebugConfig::default();
    let color = polygon_fill_color(&config, 3, NavDebugFlags::empty());
    assert!((color[0] - 0.2).abs() < 1e-4);
}

#[test]
fn active_polygon_vertices_respects_vertex_count() {
    let vertices = vec![Vec3::ZERO, Vec3::X, Vec3::new(1.0, 0.0, 1.0), Vec3::Z];
    let polygon = NavMeshPolygon3D {
        vertex_indices: [
            0,
            1,
            2,
            NavMeshPolygon3D::SENTINEL,
            NavMeshPolygon3D::SENTINEL,
            NavMeshPolygon3D::SENTINEL,
        ],
        vertex_count: 3,
        ..Default::default()
    };
    assert_eq!(active_polygon_vertices(&polygon, &vertices).len(), 3);
}
