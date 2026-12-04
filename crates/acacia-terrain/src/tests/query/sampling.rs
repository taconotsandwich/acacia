use super::*;

#[test]
fn r16_flat_terrain_returns_min_height_at_zero_sample() {
    let map = build_r16_heightmap(4, 0);
    let h = sample_height_bilinear(&map, HeightmapFormat::R16Unorm, 4, (-50.0, 500.0), (0.5, 0.5));
    assert!((h - -50.0).abs() < 0.01, "got {h}");
}

#[test]
fn r16_flat_terrain_returns_max_height_at_full_sample() {
    let map = build_r16_heightmap(4, u16::MAX);
    let h = sample_height_bilinear(&map, HeightmapFormat::R16Unorm, 4, (-50.0, 500.0), (0.5, 0.5));
    assert!((h - 500.0).abs() < 0.01, "got {h}");
}

#[test]
fn r32_returns_raw_value_clamped_to_range() {
    let map = build_r32_heightmap(4, 123.0);
    let h = sample_height_bilinear(&map, HeightmapFormat::R32Float, 4, (-50.0, 500.0), (0.5, 0.5));
    assert!((h - 123.0).abs() < 0.01);
}

#[test]
fn out_of_range_uv_clamps_to_edge() {
    let map = build_r16_heightmap(4, u16::MAX);
    let h_neg = sample_height_bilinear(&map, HeightmapFormat::R16Unorm, 4, (-50.0, 500.0), (-1.0, -1.0));
    let h_big = sample_height_bilinear(&map, HeightmapFormat::R16Unorm, 4, (-50.0, 500.0), (2.0, 2.0));
    assert!((h_neg - 500.0).abs() < 0.01);
    assert!((h_big - 500.0).abs() < 0.01);
}

#[test]
fn undersized_heightmap_returns_min_height() {
    let h = sample_height_bilinear(&[0u8], HeightmapFormat::R16Unorm, 4, (-50.0, 500.0), (0.5, 0.5));
    assert_eq!(h, -50.0);
}

#[test]
fn zero_resolution_returns_min_height() {
    let h = sample_height_bilinear(&[], HeightmapFormat::R16Unorm, 0, (-50.0, 500.0), (0.5, 0.5));
    assert_eq!(h, -50.0);
}

// Property: for any UV in
// [0, 1] and any height_range, the sampled value is clamped to
// [min_height, max_height].
proptest! {
    #[test]
    fn r16_sample_is_always_within_height_range(
        min in -1000.0f32..1000.0,
        range in 0.1f32..10_000.0,
        raw_value in any::<u16>(),
        u in 0.0f32..=1.0,
        v in 0.0f32..=1.0,
    ) {
        let max = min + range;
        let map = build_r16_heightmap(8, raw_value);
        let h = sample_height_bilinear(
            &map,
            HeightmapFormat::R16Unorm,
            8,
            (min, max),
            (u, v),
        );
        prop_assert!(h >= min - 1e-3 && h <= max + 1e-3, "got {h}, range [{min}, {max}]");
    }

    /// R32 path also clamps despite the heightmap not being
    /// pre-normalised. Catches a regression where the clamp at
    /// the end of `sample_height_bilinear` is accidentally dropped.
    #[test]
    fn r32_sample_is_always_within_height_range(
        min in -1000.0f32..1000.0,
        range in 0.1f32..1000.0,
        raw_value in -100_000.0f32..100_000.0,
        u in 0.0f32..=1.0,
        v in 0.0f32..=1.0,
    ) {
        let max = min + range;
        let map = build_r32_heightmap(8, raw_value);
        let h = sample_height_bilinear(
            &map,
            HeightmapFormat::R32Float,
            8,
            (min, max),
            (u, v),
        );
        prop_assert!(h >= min - 1e-3 && h <= max + 1e-3, "got {h}, range [{min}, {max}]");
    }
}

#[test]
fn nearest_returns_value_at_clamped_coord() {
    let mut map = build_r16_heightmap(4, 0);
    // Patch vertex (2, 1) to u16::MAX.
    let idx = (4 + 2) * 2;
    map[idx..idx + 2].copy_from_slice(&u16::MAX.to_le_bytes());
    let h = sample_height_nearest(&map, HeightmapFormat::R16Unorm, 4, (-50.0, 500.0), 2, 1);
    assert!((h - 500.0).abs() < 0.01);
}

#[test]
fn normal_on_flat_terrain_is_straight_up() {
    let map = build_r16_heightmap(8, 1234);
    let n = sample_normal_central_difference(&map, HeightmapFormat::R16Unorm, 8, (-50.0, 500.0), 256.0, 3, 3);
    assert!((n.y - 1.0).abs() < 1e-4, "got {n:?}");
    assert!(n.x.abs() < 1e-4);
    assert!(n.z.abs() < 1e-4);
}

#[test]
fn normal_on_ramp_tilts_against_gradient() {
    // Build a heightmap rising in +x: each column gets a higher
    // u16 value. Normal should tilt in -x.
    let res: u32 = 8;
    let mut map = Vec::with_capacity((res * res) as usize * 2);
    for _ in 0..res {
        for x in 0..res {
            let step = (u16::MAX as u32 / (res - 1)) as u16;
            let v = (x as u16).saturating_mul(step);
            map.extend_from_slice(&v.to_le_bytes());
        }
    }
    let n = sample_normal_central_difference(&map, HeightmapFormat::R16Unorm, res, (0.0, 100.0), 256.0, 3, 3);
    assert!(n.x < 0.0, "expected -x tilt, got {n:?}");
    assert!(n.y > 0.0);
    assert!(n.z.abs() < 1e-4);
}

// ------------------------------------------------------------------
// Hole-aware sampling
// ------------------------------------------------------------------

#[test]
fn sample_with_no_mask_matches_plain_bilinear() {
    let map = build_r16_heightmap(8, 12345);
    let plain = sample_height_bilinear(&map, HeightmapFormat::R16Unorm, 8, (-50.0, 500.0), (0.42, 0.13));
    let with_mask =
        try_sample_height_with_holes(&map, HeightmapFormat::R16Unorm, 8, (-50.0, 500.0), (0.42, 0.13), None).unwrap();
    assert!((plain - with_mask).abs() < 1e-4);
}

#[test]
fn sample_returns_none_when_a_corner_is_hole() {
    let map = build_r16_heightmap(8, 32768);
    let mut mask = HoleMask::new(8);
    // Punch a hole at (2, 2); UV (2/7, 2/7) lands exactly on it.
    mask.set_hole(2, 2, true).unwrap();
    let h = try_sample_height_with_holes(
        &map,
        HeightmapFormat::R16Unorm,
        8,
        (-50.0, 500.0),
        (2.0 / 7.0, 2.0 / 7.0),
        Some(&mask),
    );
    assert_eq!(h, None);
}

#[test]
fn sample_returns_finite_when_all_corners_are_non_hole() {
    let map = build_r16_heightmap(8, 32768);
    let mut mask = HoleMask::new(8);
    // Punch a hole far away from the sampled cell.
    mask.set_hole(7, 7, true).unwrap();
    let h = try_sample_height_with_holes(
        &map,
        HeightmapFormat::R16Unorm,
        8,
        (-50.0, 500.0),
        (0.25, 0.25),
        Some(&mask),
    )
    .unwrap();
    assert!(h.is_finite());
    assert!(h > -50.0 && h < 500.0);
}

#[test]
fn sample_returns_none_when_2_of_4_corners_are_holes() {
    // Pins the "any-corner-is-hole -> no height" rule for the mixed
    // case. The bilinear filter would
    // otherwise interpolate a finite height between two
    // non-hole corners, which would let gameplay queries walk
    // onto an invalid surface.
    let map = build_r16_heightmap(8, 32768);
    let mut mask = HoleMask::new(8);
    // UV (1.5/7, 1.5/7) falls inside the cell with corners
    // (1,1), (2,1), (1,2), (2,2). Punch two of them.
    mask.set_hole(1, 1, true).unwrap();
    mask.set_hole(2, 2, true).unwrap();
    let h = try_sample_height_with_holes(
        &map,
        HeightmapFormat::R16Unorm,
        8,
        (-50.0, 500.0),
        (1.5 / 7.0, 1.5 / 7.0),
        Some(&mask),
    );
    assert_eq!(h, None);
}

#[test]
fn sample_returns_none_when_any_one_corner_is_hole() {
    let map = build_r16_heightmap(8, 32768);
    // UV (1.5/7, 1.5/7) falls inside the cell with corners
    // (1,1), (2,1), (1,2), (2,2); each alone hides the sample.
    for (x, y) in [(1, 1), (2, 1), (1, 2), (2, 2)] {
        let mut mask = HoleMask::new(8);
        mask.set_hole(x, y, true).unwrap();
        let h = try_sample_height_with_holes(
            &map,
            HeightmapFormat::R16Unorm,
            8,
            (-50.0, 500.0),
            (1.5 / 7.0, 1.5 / 7.0),
            Some(&mask),
        );
        assert_eq!(h, None, "hole at ({x}, {y})");
    }
}

#[test]
fn sample_returns_none_when_mask_resolution_mismatches() {
    let map = build_r16_heightmap(8, 32768);
    // 4-vertex mask, but heightmap is 8-resolution.
    let mask = HoleMask::new(4);
    let h = try_sample_height_with_holes(
        &map,
        HeightmapFormat::R16Unorm,
        8,
        (-50.0, 500.0),
        (0.5, 0.5),
        Some(&mask),
    );
    assert_eq!(h, None);
}

// ------------------------------------------------------------------
// Terrain-level world-XZ sampling (failure mode tests)
// ------------------------------------------------------------------
