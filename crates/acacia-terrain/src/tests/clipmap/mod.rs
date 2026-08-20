use super::*;

fn default_config() -> (u32, u32, f32) {
    // Spec defaults: 6 LOD levels, 64 verts per edge, 1m finest cell.
    (6, 64, 1.0)
}

// -----------------------------------------------------------------
// Hand-written unit tests
// -----------------------------------------------------------------

#[test]
fn ring_count_matches_levels() {
    let state = compute_clipmap_state(Vec2::ZERO, 6, 64, 1.0);
    assert_eq!(state.rings.len(), 6);
    assert_eq!(state.levels, 6);
    assert_eq!(state.base_resolution, 64);
}

#[test]
fn level_zero_uses_finest_cell_size() {
    let state = compute_clipmap_state(Vec2::ZERO, 4, 64, 0.5);
    assert!((state.rings[0].cell_scale - 0.5).abs() < 1e-6);
    assert_eq!(state.rings[0].lod_level, 0);
}

#[test]
fn each_level_doubles_the_cell_scale() {
    let state = compute_clipmap_state(Vec2::ZERO, 5, 64, 1.0);
    for (i, ring) in state.rings.iter().enumerate() {
        let expected = (1u32 << i) as f32;
        assert!(
            (ring.cell_scale - expected).abs() < 1e-4,
            "level {i}: got {}, expected {expected}",
            ring.cell_scale,
        );
    }
}

/// Phase Gate property: clipmap LOD selection is monotonically
/// coarser with distance — for every adjacent pair of rings the
/// outer ring's scale is strictly greater than the inner ring's.
#[test]
fn ring_scales_are_strictly_increasing() {
    let (levels, base_res, finest) = default_config();
    let state = compute_clipmap_state(Vec2::new(123.4, -56.7), levels, base_res, finest);
    for window in state.rings.windows(2) {
        assert!(
            window[0].cell_scale < window[1].cell_scale,
            "non-monotonic: {} -> {}",
            window[0].cell_scale,
            window[1].cell_scale,
        );
    }
}

#[test]
fn ring_corner_is_snapped_to_its_own_grid() {
    // Camera at a sub-texel position: each ring's corner must still
    // land exactly on its own grid.
    let state = compute_clipmap_state(Vec2::new(1.3, -2.7), 4, 64, 1.0);
    for ring in &state.rings {
        let ts = ring.cell_scale;
        // Snapped value modulo ts is approximately zero (within FP noise).
        let rx = ring.world_offset.x - (ring.world_offset.x / ts).round() * ts;
        let ry = ring.world_offset.y - (ring.world_offset.y / ts).round() * ts;
        assert!(
            rx.abs() < ts * 1e-4,
            "x not snapped: {} mod {}",
            ring.world_offset.x,
            ts
        );
        assert!(
            ry.abs() < ts * 1e-4,
            "y not snapped: {} mod {}",
            ring.world_offset.y,
            ts
        );
    }
}

#[test]
fn ring_extent_matches_cell_scale_times_base_resolution() {
    let state = compute_clipmap_state(Vec2::ZERO, 4, 64, 2.0);
    for (i, ring) in state.rings.iter().enumerate() {
        let expected = ring.cell_scale * 64.0;
        assert!(
            (ring.extent(64) - expected).abs() < 1e-3,
            "level {i}: extent {} != {}",
            ring.extent(64),
            expected,
        );
    }
}

#[test]
fn zero_levels_returns_empty_state() {
    let state = compute_clipmap_state(Vec2::ZERO, 0, 64, 1.0);
    assert!(state.rings.is_empty());
    assert_eq!(state.levels, 0);
}

#[test]
fn zero_base_resolution_returns_empty_state() {
    let state = compute_clipmap_state(Vec2::ZERO, 4, 0, 1.0);
    assert!(state.rings.is_empty());
    assert_eq!(state.base_resolution, 0);
}

#[test]
fn invalid_input_returns_fully_zeroed_state() {
    // Review fix: previously, invalid input returned an empty
    // `rings` vector but preserved the input `levels` /
    // `base_resolution` — inconsistent state callers checking
    // `state.levels > 0` would misread as "there are rings".
    for invalid in [
        compute_clipmap_state(Vec2::ZERO, 0, 64, 1.0),
        compute_clipmap_state(Vec2::ZERO, 4, 0, 1.0),
        compute_clipmap_state(Vec2::ZERO, 4, 64, 0.0),
        compute_clipmap_state(Vec2::ZERO, 4, 64, f32::NAN),
        compute_clipmap_state(Vec2::ZERO, 4, 64, -1.0),
    ] {
        assert!(invalid.rings.is_empty());
        assert_eq!(
            invalid.levels, 0,
            "levels should be zeroed on invalid input"
        );
        assert_eq!(
            invalid.base_resolution, 0,
            "base_resolution should be zeroed"
        );
    }
}

#[test]
fn levels_above_cap_are_clamped_not_overflowed() {
    // Adversarial Finding #2: without the MAX_CLIPMAP_LEVELS clamp,
    // `1u32 << level` would panic for level >= 32. Verify both that
    // levels are silently clamped AND that the produced ring count
    // matches the cap.
    let state = compute_clipmap_state(Vec2::ZERO, 64, 32, 1.0);
    assert_eq!(state.rings.len(), MAX_CLIPMAP_LEVELS as usize);
    assert_eq!(state.levels, MAX_CLIPMAP_LEVELS);
    // Sanity: the largest cell_scale produced is `1 << (cap-1)` = 32768
    // for finest=1.0, cap=16 — well within f32 precision.
    let largest = state.rings.last().unwrap().cell_scale;
    assert!(largest.is_finite() && largest > 0.0);
}

#[test]
fn non_finite_cell_size_returns_empty_state() {
    let state = compute_clipmap_state(Vec2::ZERO, 4, 64, f32::NAN);
    assert!(state.rings.is_empty());
    let state = compute_clipmap_state(Vec2::ZERO, 4, 64, f32::INFINITY);
    assert!(state.rings.is_empty());
    let state = compute_clipmap_state(Vec2::ZERO, 4, 64, -1.0);
    assert!(state.rings.is_empty());
}

#[test]
fn snap_to_grid_basic_cases() {
    assert_eq!(snap_to_grid(0.0, 1.0), 0.0);
    assert_eq!(snap_to_grid(1.7, 1.0), 1.0);
    assert_eq!(snap_to_grid(-0.5, 1.0), -1.0);
    assert_eq!(snap_to_grid(8.0, 4.0), 8.0);
    assert_eq!(snap_to_grid(9.0, 4.0), 8.0);
    assert_eq!(snap_to_grid(11.999, 4.0), 8.0);
}

#[test]
fn snap_to_grid_rejects_non_positive_step() {
    assert_eq!(snap_to_grid(5.0, 0.0), 0.0);
    assert_eq!(snap_to_grid(5.0, -1.0), 0.0);
    assert_eq!(snap_to_grid(5.0, f32::NAN), 0.0);
    assert_eq!(snap_to_grid(5.0, f32::INFINITY), 0.0);
}

#[test]
fn snap_to_grid_handles_non_finite_value() {
    assert_eq!(snap_to_grid(f32::NAN, 1.0), 0.0);
    assert_eq!(snap_to_grid(f32::INFINITY, 1.0), 0.0);
}

#[test]
fn ring_vertex_count_matches_base_resolution_squared() {
    let state = compute_clipmap_state(Vec2::ZERO, 4, 16, 1.0);
    for ring in &state.rings {
        let verts = ring_vertex_positions(ring, 16);
        assert_eq!(verts.len(), 16 * 16);
    }
}

#[test]
fn ring_vertex_first_position_is_world_offset() {
    let state = compute_clipmap_state(Vec2::new(0.0, 0.0), 2, 8, 1.0);
    let verts = ring_vertex_positions(&state.rings[0], 8);
    assert_eq!(verts[0], state.rings[0].world_offset);
}

#[test]
fn ring_vertex_step_matches_cell_scale() {
    let state = compute_clipmap_state(Vec2::ZERO, 1, 4, 2.5);
    let verts = ring_vertex_positions(&state.rings[0], 4);
    // Step from (0, 0) to (1, 0) on the ring grid.
    let dx = (verts[1].x - verts[0].x).abs();
    assert!((dx - 2.5).abs() < 1e-4, "got {dx}");
}

#[test]
fn ring_vertex_positions_returns_empty_for_zero_resolution() {
    let ring = ClipmapRingInstance {
        world_offset: Vec2::ZERO,
        cell_scale: 1.0,
        lod_level: 0,
        heightmap_uv_offset: Vec2::ZERO,
        heightmap_uv_scale: Vec2::ONE,
    };
    assert!(ring_vertex_positions(&ring, 0).is_empty());
}

/// Spec §15 Phase Gate "Clipmap geometry snapshot": render a flat
/// terrain (all heights = 0) with 4 LOD levels and capture the
/// vertex positions of the first 128 vertices per ring. The
/// snapshot compares against a checked-in reference; any drift in
/// clipmap math or grid snapping requires an explicit snapshot
/// update.
///
/// The camera is parked at the origin so the snapshot is
/// deterministic. `base_resolution = 64` matches the spec default.
#[test]
fn clipmap_first_128_vertices_per_ring_snapshot() {
    let levels = 4;
    let base_resolution = 64;
    let state = compute_clipmap_state(Vec2::ZERO, levels, base_resolution, 1.0);
    // Per-level: take the first 128 vertices in row-major order.
    let mut rows: Vec<(u32, Vec<(f32, f32)>)> = Vec::new();
    for ring in &state.rings {
        let verts = ring_vertex_positions(ring, base_resolution);
        let head: Vec<(f32, f32)> = verts.iter().take(128).map(|v| (v.x, v.y)).collect();
        rows.push((ring.lod_level, head));
    }
    insta::assert_debug_snapshot!("clipmap_first_128_vertices_per_ring", rows);
}

// -----------------------------------------------------------------
// Property-based tests (Phase Gate)
// -----------------------------------------------------------------

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Phase Gate: clipmap LOD selection is monotonically
        /// coarser with distance — across every legal config and
        /// camera position, every adjacent ring pair must satisfy
        /// `ring[i].cell_scale < ring[i+1].cell_scale`.
        #[test]
        fn ring_scales_strictly_increase(
            cam_x in -10_000.0f32..10_000.0,
            cam_y in -10_000.0f32..10_000.0,
            levels in 1u32..=8,
            base_res in 1u32..=128,
            finest in 0.1f32..=4.0,
        ) {
            let state = compute_clipmap_state(
                Vec2::new(cam_x, cam_y),
                levels,
                base_res,
                finest,
            );
            for window in state.rings.windows(2) {
                prop_assert!(
                    window[0].cell_scale < window[1].cell_scale,
                    "level scales not strictly increasing: {} -> {}",
                    window[0].cell_scale,
                    window[1].cell_scale,
                );
            }
        }

        /// Phase Gate: grid snapping eliminates sub-texel offsets.
        /// `snap_to_grid(p, ts)` must be an integer multiple of
        /// `ts` for any finite `p` and positive `ts` — i.e.
        /// `snapped % ts` is below the FP-noise floor.
        #[test]
        fn snap_to_grid_produces_grid_aligned_value(
            value in -1_000_000.0f32..1_000_000.0,
            step in 0.001f32..=1024.0,
        ) {
            let snapped = snap_to_grid(value, step);
            // Use round() to compute the nearest multiple, then check
            // the residual is within `f32::EPSILON * step` worth of
            // FP noise.
            let multiples = (snapped / step).round();
            let residual = (snapped - multiples * step).abs();
            let tolerance = step * 1e-4;
            prop_assert!(
                residual <= tolerance,
                "snapped {snapped} not on grid (step {step}): residual {residual}",
            );
        }

        /// Per-ring world_offset must lie on its own ring's grid.
        /// This is the spec's "Grid snapping eliminates sub-texel
        /// offsets" property as it actually appears in
        /// `ClipmapRingInstance`.
        #[test]
        fn every_ring_corner_lies_on_its_own_grid(
            cam_x in -1_000.0f32..1_000.0,
            cam_y in -1_000.0f32..1_000.0,
            levels in 1u32..=6,
            base_res in 16u32..=128,
            finest in 0.25f32..=2.0,
        ) {
            let state = compute_clipmap_state(
                Vec2::new(cam_x, cam_y),
                levels,
                base_res,
                finest,
            );
            for ring in &state.rings {
                let ts = ring.cell_scale;
                let rx_multiples = (ring.world_offset.x / ts).round();
                let ry_multiples = (ring.world_offset.y / ts).round();
                let rx_residual = (ring.world_offset.x - rx_multiples * ts).abs();
                let ry_residual = (ring.world_offset.y - ry_multiples * ts).abs();
                let tolerance = ts * 1e-3;
                prop_assert!(
                    rx_residual <= tolerance && ry_residual <= tolerance,
                    "ring at level {} offset ({}, {}) not snapped to ts={}",
                    ring.lod_level, ring.world_offset.x, ring.world_offset.y, ts,
                );
            }
        }

        /// Doubling rule: ring at level `i` has cell_scale equal to
        /// `finest * 2^i`. Catches a regression where the doubling
        /// is replaced with something else (e.g. linear scaling).
        #[test]
        fn cell_scale_doubles_per_level(
            levels in 1u32..=8,
            finest in 0.5f32..=4.0,
        ) {
            let state = compute_clipmap_state(Vec2::ZERO, levels, 32, finest);
            for (i, ring) in state.rings.iter().enumerate() {
                let expected = finest * (1u32 << i) as f32;
                prop_assert!(
                    (ring.cell_scale - expected).abs() < 1e-3 * expected,
                    "level {i}: cell_scale {} != expected {expected}",
                    ring.cell_scale,
                );
            }
        }
    }
}
