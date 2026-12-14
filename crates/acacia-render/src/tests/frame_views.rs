use super::*;

#[test]
fn jitter_support_expands_the_same_unprojected_frustum() {
    let exact = frustum_corners_world(Mat4::IDENTITY, 0.0, 1.0, Vec2::ZERO);
    let padded = frustum_corners_world(Mat4::IDENTITY, 0.0, 1.0, Vec2::new(0.1, 0.2));
    assert_eq!(exact[0], Vec3::new(-1.0, -1.0, 0.0));
    assert_eq!(padded[0], Vec3::new(-1.1, -1.2, 0.0));
    assert_eq!(padded[7], Vec3::new(1.1, 1.2, 1.0));
}

#[test]
fn box_corners_are_the_eight_extremes_joined_by_axis_aligned_wire_edges() {
    let min = [-1.0, -2.0, -3.0];
    let max = [4.0, 5.0, 6.0];
    let corners = aabb_corners(min, max);
    assert_eq!(
        corners,
        [
            [-1.0, -2.0, -3.0],
            [4.0, -2.0, -3.0],
            [4.0, 5.0, -3.0],
            [-1.0, 5.0, -3.0],
            [-1.0, -2.0, 6.0],
            [4.0, -2.0, 6.0],
            [4.0, 5.0, 6.0],
            [-1.0, 5.0, 6.0],
        ]
    );
    for (start, end) in WIRE_BOX_EDGES {
        let differing = (0..3)
            .filter(|&axis| corners[start][axis] != corners[end][axis])
            .count();
        assert_eq!(differing, 1, "edge {start}-{end} runs along one axis");
    }
}

#[test]
fn hiz_mip_dims_halve_each_level_and_clamp_to_one() {
    assert_eq!(hiz_mip_dims(16, 8, 0), (16, 8));
    assert_eq!(hiz_mip_dims(16, 8, 1), (8, 4));
    assert_eq!(hiz_mip_dims(16, 8, 2), (4, 2));
    assert_eq!(hiz_mip_dims(16, 8, 4), (1, 1));
    assert_eq!(hiz_mip_dims(0, 4, 0), (1, 4));
}
