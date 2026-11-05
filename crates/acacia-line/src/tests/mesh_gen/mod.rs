use super::*;

#[test]
fn empty_points_returns_empty() {
    let (verts, idxs) = generate_ribbon(
        &[],
        &[],
        &[],
        Vec3::ZERO,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Stretch,
    );
    assert!(verts.is_empty());
    assert!(idxs.is_empty());
}

#[test]
fn single_point_returns_empty() {
    let (verts, idxs) = generate_ribbon(
        &[Vec3::ZERO],
        &[1.0],
        &[[1.0; 4]],
        Vec3::ZERO,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Stretch,
    );
    assert!(verts.is_empty());
    assert!(idxs.is_empty());
}

#[test]
fn two_points_vertex_count() {
    let points = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
    let widths = vec![1.0, 1.0];
    let colors = vec![[1.0; 4]; 2];
    let camera = Vec3::new(0.0, 0.0, 5.0);

    let (verts, idxs) = generate_ribbon(
        &points,
        &widths,
        &colors,
        camera,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Stretch,
    );
    assert_eq!(verts.len(), 4); // 2 points * 2 verts each
    assert_eq!(idxs.len(), 6); // 1 segment * 6 indices
}

#[test]
fn vertex_count_correctness() {
    // For N points: 2N vertices, 6(N-1) indices
    for n in [2, 3, 5, 10, 100] {
        let points: Vec<Vec3> = (0..n).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
        let widths = vec![1.0; n];
        let colors = vec![[1.0; 4]; n];
        let camera = Vec3::new(0.0, 0.0, 5.0);

        let (verts, idxs) = generate_ribbon(
            &points,
            &widths,
            &colors,
            camera,
            Vec3::Z,
            LineAlignment::View,
            TextureMode::Stretch,
        );
        assert_eq!(verts.len(), 2 * n, "vertex count for n={n}");
        assert_eq!(idxs.len(), 6 * (n - 1), "index count for n={n}");
    }
}

#[test]
fn uv_stretch_monotonic_and_bounds() {
    let points: Vec<Vec3> = (0..10)
        .map(|i| Vec3::new(i as f32, (i as f32).sin(), 0.0))
        .collect();
    let widths = vec![1.0; 10];
    let colors = vec![[1.0; 4]; 10];
    let camera = Vec3::new(0.0, 0.0, 10.0);

    let (verts, _) = generate_ribbon(
        &points,
        &widths,
        &colors,
        camera,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Stretch,
    );

    // Extract UV.x from left vertices (even indices)
    let uvs: Vec<f32> = verts.iter().step_by(2).map(|v| v.uv[0]).collect();

    // Should start at 0.0
    assert!((uvs[0] - 0.0).abs() < 1e-6, "first UV.x should be 0.0");
    // Should end at 1.0
    assert!(
        (uvs[uvs.len() - 1] - 1.0).abs() < 1e-6,
        "last UV.x should be 1.0"
    );
    // Should be monotonically non-decreasing
    for i in 1..uvs.len() {
        assert!(
            uvs[i] >= uvs[i - 1] - 1e-6,
            "UV.x should be monotonic at i={i}"
        );
    }
}

#[test]
fn uv_v_coordinates() {
    let points = vec![Vec3::ZERO, Vec3::X];
    let widths = vec![1.0; 2];
    let colors = vec![[1.0; 4]; 2];
    let camera = Vec3::new(0.0, 0.0, 5.0);

    let (verts, _) = generate_ribbon(
        &points,
        &widths,
        &colors,
        camera,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Stretch,
    );

    // Left vertices (even) should have V=0, right (odd) should have V=1
    for (i, v) in verts.iter().enumerate() {
        if i % 2 == 0 {
            assert_eq!(v.uv[1], 0.0, "left vertex UV.y should be 0.0");
        } else {
            assert_eq!(v.uv[1], 1.0, "right vertex UV.y should be 1.0");
        }
    }
}

#[test]
fn billboard_faces_camera() {
    let camera = Vec3::new(0.0, 0.0, 10.0);
    let points = vec![
        Vec3::new(-2.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, 0.0),
    ];
    let widths = vec![1.0; 3];
    let colors = vec![[1.0; 4]; 3];

    let (verts, idxs) = generate_ribbon(
        &points,
        &widths,
        &colors,
        camera,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Stretch,
    );

    // For each triangle, check that the face normal is roughly aligned with
    // the view direction from the triangle center to the camera.
    for tri in idxs.chunks(3) {
        let v0 = Vec3::from(verts[tri[0] as usize].position);
        let v1 = Vec3::from(verts[tri[1] as usize].position);
        let v2 = Vec3::from(verts[tri[2] as usize].position);

        let center = (v0 + v1 + v2) / 3.0;
        let view_dir = (camera - center).normalize();
        let face_normal = (v1 - v0).cross(v2 - v0).normalize_or_zero();

        let dot = face_normal.dot(view_dir).abs();
        assert!(
            dot > 0.9,
            "face normal should roughly face camera, got dot={dot}"
        );
    }
}

#[test]
fn width_interpolation() {
    let points = vec![
        Vec3::ZERO,
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, 0.0),
    ];
    let widths = interpolate_widths(&points, 2.0, 0.0);
    assert_eq!(widths.len(), 3);
    assert!((widths[0] - 2.0).abs() < 1e-6);
    assert!((widths[2] - 0.0).abs() < 1e-6);
    // Middle should be ~1.0
    assert!((widths[1] - 1.0).abs() < 1e-6);
}

#[test]
fn color_interpolation() {
    let points = vec![Vec3::ZERO, Vec3::X];
    let start = [1.0, 0.0, 0.0, 1.0];
    let end = [0.0, 1.0, 0.0, 1.0];
    let colors = interpolate_colors(&points, &start, &end);
    assert_eq!(colors.len(), 2);
    assert_eq!(colors[0], start);
    assert_eq!(colors[1], end);
}

#[test]
fn zero_width_no_panic() {
    let points = vec![Vec3::ZERO, Vec3::X];
    let widths = vec![0.0, 0.0];
    let colors = vec![[1.0; 4]; 2];
    let camera = Vec3::new(0.0, 0.0, 5.0);

    let (verts, idxs) = generate_ribbon(
        &points,
        &widths,
        &colors,
        camera,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Stretch,
    );
    assert_eq!(verts.len(), 4);
    assert_eq!(idxs.len(), 6);
}

#[test]
fn negative_width_clamped() {
    let points = vec![Vec3::ZERO, Vec3::X];
    let widths = vec![-1.0, -2.0];
    let colors = vec![[1.0; 4]; 2];
    let camera = Vec3::new(0.0, 0.0, 5.0);

    let (verts, _) = generate_ribbon(
        &points,
        &widths,
        &colors,
        camera,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Stretch,
    );
    // Negative widths should be clamped to 0, so left == right position
    for pair in verts.chunks(2) {
        assert_eq!(pair[0].position, pair[1].position);
    }
}

#[test]
fn transform_z_alignment() {
    let camera = Vec3::new(0.0, 10.0, 0.0);
    let points = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
    let widths = vec![2.0; 2];
    let colors = vec![[1.0; 4]; 2];

    let (verts, _) = generate_ribbon(
        &points,
        &widths,
        &colors,
        camera,
        Vec3::Z,
        LineAlignment::TransformZ,
        TextureMode::Stretch,
    );

    // With TransformZ and X-axis tangent, normal = cross(X, Z) = -Y
    // So vertices should be displaced in the Y direction
    assert_eq!(verts.len(), 4);
    let left = Vec3::from(verts[0].position);
    let right = Vec3::from(verts[1].position);
    let diff = left - right;
    // Should be displaced along Y (or -Y)
    assert!(diff.y.abs() > 1.0, "TransformZ should displace along Y");
}

#[test]
fn tile_texture_mode_uses_distance() {
    let points = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(3.0, 0.0, 0.0),
        Vec3::new(7.0, 0.0, 0.0),
    ];
    let widths = vec![1.0; 3];
    let colors = vec![[1.0; 4]; 3];
    let camera = Vec3::new(0.0, 0.0, 5.0);

    let (verts, _) = generate_ribbon(
        &points,
        &widths,
        &colors,
        camera,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Tile,
    );

    let u0 = verts[0].uv[0];
    let u1 = verts[2].uv[0];
    let u2 = verts[4].uv[0];

    assert!((u0 - 0.0).abs() < 1e-6);
    assert!((u1 - 3.0).abs() < 1e-6);
    assert!((u2 - 7.0).abs() < 1e-6);
}

#[test]
fn rounded_corner_adds_interpolated_sections() {
    let points = vec![Vec3::NEG_X, Vec3::ZERO, Vec3::Y];
    let widths = vec![1.0; 3];
    let colors = vec![[1.0; 4]; 3];

    let (vertices, indices) = generate_ribbon_with_options(
        &points,
        &widths,
        &colors,
        Vec3::Z * 5.0,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Stretch,
        RibbonOptions {
            corner_vertices: 2,
            ..Default::default()
        },
    );

    assert_eq!(vertices.len(), 12);
    assert_eq!(indices.len(), 30);
    let corner_left: Vec<Vec3> = vertices[2..10]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Vec3::from(pair[0].position))
        .collect();
    assert_eq!(corner_left.len(), 4);
    assert!(
        corner_left
            .iter()
            .all(|position| (position.length() - 0.5).abs() < 1e-5)
    );
    assert!(corner_left.windows(2).all(|pair| pair[0] != pair[1]));
}

#[test]
fn rounded_caps_add_fans_beyond_line_endpoints() {
    let points = vec![Vec3::ZERO, Vec3::X];
    let widths = vec![1.0; 2];
    let colors = vec![[1.0; 4]; 2];

    let (vertices, indices) = generate_ribbon_with_options(
        &points,
        &widths,
        &colors,
        Vec3::Z * 5.0,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Stretch,
        RibbonOptions {
            end_cap_vertices: 2,
            ..Default::default()
        },
    );

    assert_eq!(vertices.len(), 14);
    assert_eq!(indices.len(), 24);
    let positions: Vec<Vec3> = vertices
        .iter()
        .map(|vertex| Vec3::from(vertex.position))
        .collect();
    assert!(positions.iter().any(|position| position.x < -0.42));
    assert!(positions.iter().any(|position| position.x > 1.42));
}

#[test]
fn closed_ribbon_connects_back_to_first_point_without_caps() {
    let points = vec![Vec3::ZERO, Vec3::X, Vec3::Y];
    let widths = vec![1.0; 3];
    let colors = vec![[1.0; 4]; 3];

    let (vertices, indices) = generate_ribbon_with_options(
        &points,
        &widths,
        &colors,
        Vec3::Z * 5.0,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Stretch,
        RibbonOptions {
            end_cap_vertices: 4,
            closed: true,
            ..Default::default()
        },
    );

    assert_eq!(vertices.len(), 8);
    assert_eq!(indices.len(), 18);
    assert_eq!(vertices[0].position, vertices[6].position);
    assert_eq!(vertices[1].position, vertices[7].position);
}

#[test]
fn rounded_subdivision_counts_are_bounded() {
    let points = vec![Vec3::NEG_X, Vec3::ZERO, Vec3::Y];
    let widths = vec![1.0; 3];
    let colors = vec![[1.0; 4]; 3];

    let (vertices, _) = generate_ribbon_with_options(
        &points,
        &widths,
        &colors,
        Vec3::Z * 5.0,
        Vec3::Z,
        LineAlignment::View,
        TextureMode::Stretch,
        RibbonOptions {
            corner_vertices: u32::MAX,
            end_cap_vertices: u32::MAX,
            closed: false,
        },
    );

    let corner_sections = MAX_ROUND_SUBDIVISIONS as usize + 2;
    let cap_vertices = MAX_ROUND_SUBDIVISIONS as usize + 3;
    assert_eq!(vertices.len(), (corner_sections + 2) * 2 + cap_vertices * 2);
}
