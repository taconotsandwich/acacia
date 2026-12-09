//! Regression snapshot: dithered LOD crossfade output.
//!
//! > Reference image comparing LOD crossfade output (dithered transition)
//! > against a ground-truth image at the transition distance. Dither pattern
//! > must match exactly since it is a deterministic screen-space function.
//!
//! The dither pattern is the `lod_dither_discard` function from
//! `shaders/common/lod_dither.wgsl`, which delegates to
//! `interleaved_gradient_noise` in `shaders/common/noise.wgsl`. Both functions
//! are pure, deterministic, screen-space (no GPU state, no time, no scene).
//!
//! Rather than render through the GPU and read back a fragment-shader output
//! whose pixel-exactness depends on driver, MSAA, and rasterization order,
//! this test ports the WGSL helpers byte-for-byte into Rust and snapshots
//! their output. The Rust port and the WGSL implementation share a single
//! arithmetic recipe; any drift will appear as either a CPU snapshot churn
//! (this test) or a visible LOD pop on the GPU (caught by review).
//!
//! Snapshot strategy: a 16x16 grid of pixels at factor=0.5 produces a 256-bit
//! discard mask, serialized as 64 hex digits (4 bits per char). Two degenerate
//! cases (factor=0.0 and factor=1.0) are also asserted directly to lock down
//! the trivial branches of `lod_dither_discard`.
//!
//! A crossfading entity draws its current level with factor `f` and its next
//! level with `-f`; the complement test asserts the two masks partition the
//! grid, so every pixel shows exactly one level.

/// Rust port of `interleaved_gradient_noise` from `shaders/common/noise.wgsl`:
///
/// ```wgsl
/// fn interleaved_gradient_noise(pixel: vec2<f32>) -> f32 {
///     let magic = vec3<f32>(0.06711056, 0.00583715, 52.9829189);
///     return fract(magic.z * fract(dot(pixel, magic.xy)));
/// }
/// ```
fn interleaved_gradient_noise(px: f32, py: f32) -> f32 {
    let mx = 0.06711056f32;
    let my = 0.00583715f32;
    let mz = 52.982_918_f32;
    let dot = px * mx + py * my;
    (mz * dot.fract()).fract()
}

/// Rust port of `lod_dither_discard` from `shaders/common/lod_dither.wgsl`.
fn lod_dither_discard(px: f32, py: f32, factor: f32) -> bool {
    if factor == 0.0 {
        return false;
    }
    if factor >= 1.0 {
        return true;
    }
    let noise = interleaved_gradient_noise(px, py);
    if factor > 0.0 {
        return noise < factor;
    }
    noise >= -factor
}

/// Trivial branch: `factor == 0.0` short-circuits to "keep every pixel"
/// regardless of screen position. Guards against accidental fall-through into
/// the noise path when nothing should be discarded.
#[test]
fn factor_zero_discards_no_pixels() {
    for y in 0..16 {
        for x in 0..16 {
            assert!(
                !lod_dither_discard(x as f32, y as f32, 0.0),
                "factor=0.0 must keep all pixels (failed at ({x},{y}))"
            );
        }
    }
}

/// Trivial branch: `factor == 1.0` short-circuits to "discard every pixel"
/// regardless of screen position. Symmetric to the factor=0 case.
#[test]
fn factor_one_discards_every_pixel() {
    for y in 0..16 {
        for x in 0..16 {
            assert!(
                lod_dither_discard(x as f32, y as f32, 1.0),
                "factor=1.0 must discard all pixels (failed at ({x},{y}))"
            );
        }
    }
}

/// The incoming level's factor `-f` keeps exactly the pixels the outgoing
/// level's `f` discards, so the two draws of a crossfade never both cover a
/// pixel and never both leave one uncovered, at any point of the band.
#[test]
fn negative_factor_keeps_exactly_the_pixels_its_positive_factor_discards() {
    for factor in [0.125f32, 0.25, 0.5, 0.75, 1.0] {
        for y in 0..16 {
            for x in 0..16 {
                let (px, py) = (x as f32, y as f32);
                assert_ne!(
                    lod_dither_discard(px, py, factor),
                    lod_dither_discard(px, py, -factor),
                    "factor {factor} at ({x},{y}): exactly one level draws the pixel"
                );
            }
        }
    }
}

/// Insta snapshot: dither mask at factor=0.5 over a fixed 16x16 grid.
///
/// At a 50/50 transition factor, roughly half of the 256 pixels should be
/// discarded; the exact bit pattern is governed by the IGN hash. Encoded as
/// 64 hex chars where each hex char packs 4 row-major bits (msb=leftmost
/// pixel of that nibble). A bit of 1 means "discard"; 0 means "keep".
#[test]
fn dither_mask_16x16_at_factor_half_snapshot() {
    let factor = 0.5f32;
    let mut bits: Vec<bool> = Vec::with_capacity(256);
    for y in 0..16 {
        for x in 0..16 {
            bits.push(lod_dither_discard(x as f32, y as f32, factor));
        }
    }

    let mut hex = String::with_capacity(64);
    for nibble in bits.as_chunks::<4>().0 {
        let mut n = 0u8;
        for (i, b) in nibble.iter().enumerate() {
            if *b {
                n |= 1 << (3 - i);
            }
        }
        hex.push(char::from_digit(n as u32, 16).unwrap());
    }

    // Quick sanity: roughly half the bits should be set at factor=0.5.
    let discarded = bits.iter().filter(|b| **b).count();
    assert!(
        (96..=160).contains(&discarded),
        "expected roughly half of 256 pixels discarded at factor=0.5, got {discarded}"
    );

    insta::assert_json_snapshot!(
        "lod_dither_factor_half_16x16",
        &serde_json::json!({
            "grid_size": [16, 16],
            "factor": factor,
            "discarded_count": discarded,
            "mask_row_major_hex": hex,
        })
    );
}
