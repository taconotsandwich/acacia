use glam::Vec2;

use crate::skeleton::{MAX_CLIPPING_VERTICES_2D, SkeletonClipper2D};

fn assert_vec2_close(actual: Vec2, expected: Vec2) {
    let diff = (actual - expected).abs();
    assert!(
        diff.x < 1e-4 && diff.y < 1e-4,
        "expected {expected:?}, got {actual:?} (diff {diff:?})"
    );
}

#[test]
fn clipper_passes_through_when_inactive_and_respects_end_slot() {
    let mut clipper = SkeletonClipper2D::new();
    let pos = [Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(0.0, 10.0)];
    let uvs = [Vec2::ZERO, Vec2::X, Vec2::Y];
    let idx = [0u16, 1, 2];

    let (mut out_p, mut out_uv, mut out_i) = (Vec::new(), Vec::new(), Vec::new());
    clipper.clip_triangles(&pos, &uvs, &idx, &mut out_p, &mut out_uv, &mut out_i);
    assert_eq!(out_p, pos);
    assert_eq!(out_uv, uvs);
    assert_eq!(out_i, idx);

    // Degenerate collinear polygon and oversized polygon (> MAX_CLIPPING_VERTICES_2D) are rejected.
    assert!(!clipper.begin_clip(&[Vec2::ZERO, Vec2::X, Vec2::new(2.0, 0.0)], Some(2)));
    assert!(!clipper.is_active());

    let oversized: Vec<Vec2> = (0..=MAX_CLIPPING_VERTICES_2D)
        .map(|i| {
            let a = (i as f32) * core::f32::consts::TAU / ((MAX_CLIPPING_VERTICES_2D + 1) as f32);
            Vec2::from_angle(a) * 10.0
        })
        .collect();
    assert!(!clipper.begin_clip(&oversized, None));
    assert!(!clipper.is_active());

    // Self-cancelling bow-tie with zero signed area is rejected.
    let zero_area_bowtie = [
        Vec2::new(0.0, 0.0),
        Vec2::new(4.0, 4.0),
        Vec2::new(4.0, 0.0),
        Vec2::new(0.0, 4.0),
    ];
    assert!(!clipper.begin_clip(&zero_area_bowtie, None));
    assert!(!clipper.is_active());

    // Clockwise square is normalized to CCW and ends at slot 2.
    let cw_square = [
        Vec2::new(0.0, 0.0),
        Vec2::new(0.0, 5.0),
        Vec2::new(5.0, 5.0),
        Vec2::new(5.0, 0.0),
    ];
    assert!(clipper.begin_clip(&cw_square, Some(2)));
    assert!(clipper.is_active());
    clipper.finish_slot(1);
    assert!(clipper.is_active());
    clipper.finish_slot(2);
    assert!(!clipper.is_active());
}

#[test]
fn clipper_clips_triangles_against_convex_and_concave_masks_with_barycentric_uvs() {
    let mut clipper = SkeletonClipper2D::new();

    let quad_pos = [
        Vec2::new(0.0, 0.0),
        Vec2::new(10.0, 0.0),
        Vec2::new(10.0, 10.0),
        Vec2::new(0.0, 10.0),
    ];
    let quad_uv = [
        Vec2::new(0.0, 0.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(0.0, 1.0),
    ];
    let quad_idx = [0u16, 1, 2, 0, 2, 3];

    let convex_mask = [
        Vec2::new(2.0, 3.0),
        Vec2::new(8.0, 3.0),
        Vec2::new(8.0, 7.0),
        Vec2::new(2.0, 7.0),
    ];
    assert!(clipper.begin_clip(&convex_mask, None));
    let (mut out_p, mut out_uv, mut out_i) = (Vec::new(), Vec::new(), Vec::new());
    clipper.clip_triangles(&quad_pos, &quad_uv, &quad_idx, &mut out_p, &mut out_uv, &mut out_i);
    assert!(!out_i.is_empty());
    for (p, uv) in out_p.iter().zip(&out_uv) {
        assert_vec2_close(*uv, *p * 0.1);
    }
    assert!((triangulated_area(&out_p, &out_i) - 24.0).abs() < 1e-3);

    // Concave U-shaped mask inside [0..10]^2:
    // [0..8]x[0..6] (48) minus notch [2..6]x[2..6] (16) -> area = 32.
    let concave_u = [
        Vec2::new(0.0, 0.0),
        Vec2::new(8.0, 0.0),
        Vec2::new(8.0, 6.0),
        Vec2::new(6.0, 6.0),
        Vec2::new(6.0, 2.0),
        Vec2::new(2.0, 2.0),
        Vec2::new(2.0, 6.0),
        Vec2::new(0.0, 6.0),
    ];
    for _ in 0..3 {
        assert!(clipper.begin_clip(&concave_u, None));
        clipper.clip_triangles(&quad_pos, &quad_uv, &quad_idx, &mut out_p, &mut out_uv, &mut out_i);
        assert!(!out_i.is_empty());
        for (p, uv) in out_p.iter().zip(&out_uv) {
            assert_vec2_close(*uv, *p * 0.1);
        }
        assert!((triangulated_area(&out_p, &out_i) - 32.0).abs() < 1e-3);
        clipper.end_clip();
    }
}

fn triangulated_area(positions: &[Vec2], indices: &[u16]) -> f32 {
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|tri| {
            let a = positions[usize::from(tri[0])];
            let b = positions[usize::from(tri[1])];
            let c = positions[usize::from(tri[2])];
            (b - a).perp_dot(c - a).abs() * 0.5
        })
        .sum()
}
