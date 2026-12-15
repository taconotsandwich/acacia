use super::*;

/// Neutral chroma: every conversion leaves R, G, and B equal to the scaled luma.
const NEUTRAL: u8 = 128;

fn planes(y: Vec<u8>, u: Vec<u8>, v: Vec<u8>, y_stride: usize, uv_stride: usize) -> Yuv420Planes {
    Yuv420Planes {
        y,
        u,
        v,
        y_stride,
        uv_stride,
    }
}

fn flat(luma: u8, cb: u8, cr: u8, width: usize, height: usize) -> Yuv420Planes {
    let (chroma_width, chroma_height) = (width.div_ceil(2), height.div_ceil(2));
    planes(
        vec![luma; width * height],
        vec![cb; chroma_width * chroma_height],
        vec![cr; chroma_width * chroma_height],
        width,
        chroma_width,
    )
}

/// The canonical profile at full range, which the plane-shape tests use: they
/// are about strides and bounds, so the colour only has to be some colour.
const FULL_RANGE: FrameColor = FrameColor {
    matrix: ColorMatrix::Bt709,
    range: ColorRange::Full,
    primaries: ColorPrimaries::Bt709,
    transfer: TransferFunction::Srgb,
};

/// The canonical profile with one matrix and range chosen: primaries and
/// transfer are the output's, which is what every test above the colour-space
/// ones is about.
fn canonical(matrix: ColorMatrix, range: ColorRange) -> FrameColor {
    FrameColor {
        matrix,
        range,
        ..FrameColor::default()
    }
}

fn convert(planes: &Yuv420Planes, width: u32, height: u32, matrix: ColorMatrix, range: ColorRange) -> Vec<u8> {
    convert_in(planes, width, height, canonical(matrix, range))
}

fn convert_in(planes: &Yuv420Planes, width: u32, height: u32, color: FrameColor) -> Vec<u8> {
    yuv420_to_rgba8(planes, width, height, color).expect("planes describe a whole frame")
}

#[test]
fn limited_range_luma_endpoints_reach_black_and_white() {
    for (luma, expected) in [(16, 0), (235, 255)] {
        let source = flat(luma, NEUTRAL, NEUTRAL, 2, 2);
        let rgba = convert(&source, 2, 2, ColorMatrix::Bt709, ColorRange::Limited);
        assert_eq!(
            rgba,
            [expected, expected, expected, 255].repeat(4),
            "luma {luma} at limited range"
        );
    }
}

#[test]
fn full_range_passes_luma_through_unscaled() {
    let source = flat(128, NEUTRAL, NEUTRAL, 2, 2);
    let rgba = convert(&source, 2, 2, ColorMatrix::Bt709, ColorRange::Full);
    assert_eq!(rgba, [128, 128, 128, 255].repeat(4));
}

#[test]
fn every_pixel_of_a_two_by_two_block_shares_one_chroma_sample() {
    let source = flat(128, 255, NEUTRAL, 2, 2);
    let rgba = convert(&source, 2, 2, ColorMatrix::Bt709, ColorRange::Full);
    let pixels: Vec<&[u8; 4]> = rgba.as_chunks::<4>().0.iter().collect();
    assert_eq!(pixels.len(), 4);
    assert!(
        pixels.windows(2).all(|pair| pair[0] == pair[1]),
        "one chroma sample covers the block: {pixels:?}"
    );
    // Cb alone pushes blue up and green down, and leaves red untouched.
    assert_eq!(pixels[0][0], 128);
    assert!(pixels[0][1] < 128, "green falls: {}", pixels[0][1]);
    assert_eq!(pixels[0][2], 255, "blue saturates rather than wrapping");
}

#[test]
fn odd_dimensions_round_the_chroma_planes_up() {
    let source = flat(128, NEUTRAL, NEUTRAL, 3, 3);
    assert_eq!(source.u.len(), 4, "3x3 luma needs a 2x2 chroma plane");
    let rgba = convert(&source, 3, 3, ColorMatrix::Bt709, ColorRange::Full);
    assert_eq!(rgba.len(), 3 * 3 * 4);
}

#[test]
fn row_padding_never_reaches_the_output() {
    let padded = planes(
        vec![128, 128, 0xFF, 0xFF, 128, 128, 0xFF, 0xFF],
        vec![NEUTRAL, 0xFF],
        vec![NEUTRAL, 0xFF],
        4,
        2,
    );
    let padded = convert(&padded, 2, 2, ColorMatrix::Bt709, ColorRange::Full);
    let tight = convert(
        &flat(128, NEUTRAL, NEUTRAL, 2, 2),
        2,
        2,
        ColorMatrix::Bt709,
        ColorRange::Full,
    );
    assert_eq!(padded, tight);
}

#[test]
fn the_last_row_needs_its_own_bytes_and_no_padding_behind_them() {
    // Two rows at stride 4, but the trailing padding of the final row absent:
    // 4 + 2 bytes is exactly enough and must be accepted.
    let source = planes(vec![128; 6], vec![NEUTRAL; 1], vec![NEUTRAL; 1], 4, 1);
    assert!(yuv420_to_rgba8(&source, 2, 2, FULL_RANGE).is_ok());
}

#[test]
fn a_short_plane_is_rejected_rather_than_read_past() {
    let mut source = flat(128, NEUTRAL, NEUTRAL, 2, 2);
    source.y.pop();
    assert!(matches!(
        yuv420_to_rgba8(&source, 2, 2, FULL_RANGE),
        Err(PlaneError::Truncated {
            plane: "luma",
            len: 3,
            needed: 4,
        })
    ));
}

#[test]
fn a_stride_narrower_than_the_row_is_rejected() {
    let mut source = flat(128, NEUTRAL, NEUTRAL, 2, 2);
    source.y_stride = 1;
    assert!(matches!(
        yuv420_to_rgba8(&source, 2, 2, FULL_RANGE),
        Err(PlaneError::Stride {
            plane: "luma",
            stride: 1,
            needed: 2,
        })
    ));
}

#[test]
fn zero_dimensions_are_rejected() {
    let source = flat(128, NEUTRAL, NEUTRAL, 2, 2);
    assert!(matches!(
        yuv420_to_rgba8(&source, 0, 2, FULL_RANGE),
        Err(PlaneError::Dimensions { width: 0, height: 2 })
    ));
}

#[test]
fn the_matrix_and_the_range_both_change_the_result() {
    let source = flat(200, 90, 180, 2, 2);
    let bt709_limited = convert(&source, 2, 2, ColorMatrix::Bt709, ColorRange::Limited);
    let bt601_limited = convert(&source, 2, 2, ColorMatrix::Bt601, ColorRange::Limited);
    let bt709_full = convert(&source, 2, 2, ColorMatrix::Bt709, ColorRange::Full);
    assert_ne!(bt709_limited, bt601_limited, "matrix selection is wired");
    assert_ne!(bt709_limited, bt709_full, "range selection is wired");
}

/// Apply the shader's matrix the way WGSL does: column-major, over normalized
/// samples, giving normalized non-linear R'G'B'.
fn apply_matrix(m: &[f32; 16], luma: u8, cb: u8, cr: u8) -> [f32; 3] {
    let (y, u, v) = (f32::from(luma) / 255.0, f32::from(cb) / 255.0, f32::from(cr) / 255.0);
    [0, 1, 2].map(|row| m[row] * y + m[4 + row] * u + m[8 + row] * v + m[12 + row])
}

/// The presentation path converts in a shader and the editor's poster path
/// converts here, so the two have to be the same conversion. They share the
/// coefficients, and this is what proves the matrix packs them correctly --
/// a transposed matrix or a mis-scaled offset survives everything else.
#[test]
fn the_shader_matrix_reproduces_the_cpu_conversion() {
    for matrix in [ColorMatrix::Bt709, ColorMatrix::Bt601] {
        for range in [ColorRange::Limited, ColorRange::Full] {
            let packed = yuv_conversion_matrix(matrix, range);
            for luma in [16u8, 60, 128, 200, 235] {
                for (cb, cr) in [(16u8, 16u8), (128, 128), (128, 240), (240, 128), (200, 60)] {
                    let source = flat(luma, cb, cr, 2, 2);
                    let cpu = convert(&source, 2, 2, matrix, range);
                    let shader = apply_matrix(&packed, luma, cb, cr);
                    for (channel, value) in shader.iter().enumerate() {
                        let expected = f32::from(cpu[channel]);
                        let actual = (value.clamp(0.0, 1.0) * 255.0).round();
                        assert!(
                            (actual - expected).abs() <= 1.0,
                            "{matrix:?}/{range:?} channel {channel} at \
                             y={luma} cb={cb} cr={cr}: shader {actual}, cpu {expected}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn the_output_space_costs_nothing_to_convert_into() {
    let canonical = FrameColor::default();
    assert!(canonical.is_output_space());
    assert_eq!(canonical.primaries, ColorPrimaries::Bt709);
    assert_eq!(canonical.transfer, TransferFunction::Srgb);
    assert_eq!(canonical.gamut_conversion_matrix(), IDENTITY_GAMUT);
    assert_eq!(canonical.src_transfer_function(), canonical.dst_transfer_function());
}

/// White is the one colour every gamut matrix has to agree on: the matrices
/// are built between primaries that share the D65 white point, so equal linear
/// RGB in has to be equal linear RGB out. A matrix derived with the wrong white
/// point, or transposed, tints white and passes nothing else here.
#[test]
fn every_gamut_matrix_leaves_white_where_it_is() {
    for primaries in [ColorPrimaries::Bt709, ColorPrimaries::Bt601, ColorPrimaries::Bt2020] {
        let gamut = gamut_conversion_matrix(primaries);
        for row in 0..3 {
            let sum = gamut[row] + gamut[row + 3] + gamut[row + 6];
            assert!(
                (sum - 1.0).abs() <= 1e-3,
                "{primaries:?} row {row} sums to {sum}, so white would be tinted"
            );
        }
    }
}

/// BT.2020 is wide enough that ignoring it is visible, and the matrix is what
/// says so: a saturated primary moves by most of the range. BT.601's is the
/// identity on purpose: the engine's colour model combines H.273 values 5 and
/// 6 in one variant. Applying either SD primary set's matrix to the other's
/// content is measurably worse than applying none.
#[test]
fn bt2020_earns_a_matrix_and_bt601_deliberately_does_not() {
    assert_eq!(gamut_conversion_matrix(ColorPrimaries::Bt601), IDENTITY_GAMUT);
    let wide = gamut_conversion_matrix(ColorPrimaries::Bt2020);
    assert_ne!(wide, IDENTITY_GAMUT);
    // Pure BT.2020 green is far outside sRGB, so the matrix has to pull red and
    // blue negative to say so rather than clamping them at zero.
    assert!(wide[3] < -0.5, "green column red term is {}", wide[3]);
    assert!(wide[5] < 0.0, "green column blue term is {}", wide[5]);
}

/// The parameter form is only worth carrying if it reproduces the curves it
/// stands for. Checked against the closed forms rather than against itself.
#[test]
fn the_transfer_parameters_reproduce_the_curves_they_name() {
    let srgb = transfer_parameters(TransferFunction::Srgb);
    assert!((to_linear(0.5, srgb) - 0.214_041).abs() <= 1e-4);
    // Below the breakpoint sRGB is a straight line through the origin.
    assert!((to_linear(0.03, srgb) - 0.03 / 12.92).abs() <= 1e-6);

    for (transfer, gamma) in [(TransferFunction::Gamma22, 2.2f32), (TransferFunction::Gamma28, 2.8)] {
        let parameters = transfer_parameters(transfer);
        for encoded in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
            let want = encoded.powf(gamma);
            let got = to_linear(encoded, parameters);
            assert!(
                (got - want).abs() <= 1e-5,
                "{transfer:?} at {encoded}: {got}, want {want}"
            );
        }
    }

    let linear = transfer_parameters(TransferFunction::Linear);
    for encoded in [0.0f32, 0.3, 1.0] {
        assert!((to_linear(encoded, linear) - encoded).abs() <= 1e-6);
    }
}

/// The slow path with identity matrices has to be the fast path.
///
/// BT.601 primaries are the case that reaches it: they are not the output's,
/// so `is_output_space` is false and the whole round trip through linear light
/// runs -- with a gamut matrix that does nothing and a curve that is undone and
/// immediately reapplied. If that round trip is not lossless the canonical
/// profile is one refactor away from shifting, and nothing else would say so.
#[test]
fn undoing_and_reapplying_the_output_curve_returns_the_same_bytes() {
    let identical = FrameColor {
        primaries: ColorPrimaries::Bt601,
        ..FrameColor::default()
    };
    assert!(!identical.is_output_space());
    for luma in [16u8, 40, 90, 128, 190, 235] {
        for (cb, cr) in [(128u8, 128u8), (90, 240), (240, 60)] {
            let source = flat(luma, cb, cr, 2, 2);
            let fast = convert_in(&source, 2, 2, FrameColor::default());
            let slow = convert_in(&source, 2, 2, identical);
            for (channel, (a, b)) in fast.iter().zip(&slow).enumerate() {
                assert!(
                    a.abs_diff(*b) <= 1,
                    "y={luma} cb={cb} cr={cr} channel {channel}: fast {a}, slow {b}"
                );
            }
        }
    }
}

/// A curve the source signals and the output does not is a real shift, not a
/// rounding difference -- which is why refusing to carry the four fields would
/// have been a visible bug rather than a tidy simplification.
///
/// Gamma 2.8 is the largest of them: read as sRGB, a mid grey lands about
/// 17 levels away from where it belongs.
#[test]
fn a_source_curve_that_is_not_the_output_curve_moves_the_picture() {
    let source = flat(128, NEUTRAL, NEUTRAL, 2, 2);
    let canonical = convert_in(&source, 2, 2, FrameColor::default());
    for (transfer, least) in [
        (TransferFunction::Gamma22, 1u8),
        (TransferFunction::Gamma28, 10),
        (TransferFunction::Linear, 40),
    ] {
        let shifted = convert_in(
            &source,
            2,
            2,
            FrameColor {
                transfer,
                ..FrameColor::default()
            },
        );
        let moved = canonical[0].abs_diff(shifted[0]);
        assert!(
            moved >= least,
            "{transfer:?} moved mid grey by {moved} levels, want at least {least}"
        );
    }
}

/// Apply the shader's transfer function the way WGSL does, from the same four
/// parameters the uniform carries.
fn shader_to_linear(encoded: f32, [a, b, g, k]: [f32; 4]) -> f32 {
    if encoded < k * b {
        encoded / k
    } else {
        ((encoded + (a - 1.0)) / a).max(0.0).powf(g)
    }
}

/// The same claim `the_shader_matrix_reproduces_the_cpu_conversion` makes about
/// the matrix, for the two steps after it. The shader and `to_rgba8` are two
/// implementations of one conversion, and the readback test can only compare
/// them where a GPU exists -- this compares the arithmetic everywhere.
#[test]
fn the_shader_colour_steps_reproduce_the_cpu_conversion() {
    for primaries in [ColorPrimaries::Bt709, ColorPrimaries::Bt2020] {
        for transfer in [
            TransferFunction::Srgb,
            TransferFunction::Gamma22,
            TransferFunction::Gamma28,
            TransferFunction::Linear,
        ] {
            let color = FrameColor {
                primaries,
                transfer,
                ..FrameColor::default()
            };
            let gamut = color.gamut_conversion_matrix();
            let parameters = color.src_transfer_function();
            for encoded in [[0.0f32; 3], [0.25, 0.5, 0.75], [1.0, 0.0, 0.5], [1.0; 3]] {
                let linear = encoded.map(|channel| shader_to_linear(channel, parameters));
                let shader: [f32; 3] = std::array::from_fn(|row| {
                    (gamut[row] * linear[0] + gamut[row + 3] * linear[1] + gamut[row + 6] * linear[2]).clamp(0.0, 1.0)
                });
                let cpu = to_output_space(encoded, color);
                for (channel, value) in shader.iter().enumerate() {
                    // The CPU path ends in the output's own encoding, because
                    // it writes bytes; the shader hands linear light to a
                    // render target that encodes it. Compare where they are
                    // the same quantity.
                    let encoded_shader = from_output_linear(*value);
                    assert!(
                        (encoded_shader - cpu[channel]).abs() <= 1e-4,
                        "{primaries:?}/{transfer:?} channel {channel} at {encoded:?}: \
                         shader {encoded_shader}, cpu {}",
                        cpu[channel]
                    );
                }
            }
        }
    }
}

#[test]
fn video_frame_to_rgba8_converts_yuv420_planes() {
    let frame = crate::decode::VideoFrame {
        payload: crate::decode::FramePayload::Yuv420Planar(flat(235, NEUTRAL, NEUTRAL, 2, 2)),
        width: 2,
        height: 2,
        color: canonical(ColorMatrix::Bt709, ColorRange::Limited),
        geometry: crate::decode::DisplayGeometry::default(),
        pts: 0.0,
        duration: 0.04,
    };
    assert_eq!(
        frame.to_rgba8().expect("frame converts"),
        [255, 255, 255, 255].repeat(4)
    );
}

#[test]
fn yuv420_from_nv12_bytes_deinterleaves_and_validates_bounds() {
    let tight_y = vec![10, 20, 30, 40, 50, 60];
    let tight_ptr = tight_y.as_ptr();
    let planes = super::yuv420_from_nv12_bytes(tight_y, &[1, 2, 3, 4], 3, 2, 3, 2).expect("odd width unpacks cleanly");
    assert_eq!(planes.y.as_ptr(), tight_ptr, "tight luma reuses input allocation");
    assert_eq!(planes.y, vec![10, 20, 30, 40, 50, 60]);
    assert_eq!(planes.u, vec![1, 3]);
    assert_eq!(planes.v, vec![2, 4]);
    assert_eq!(planes.y_stride, 3);
    assert_eq!(planes.uv_stride, 2);

    let odd_five = super::yuv420_from_nv12_bytes(vec![1; 10], &[10, 11, 12, 13, 14, 15], 5, 2, 5, 3)
        .expect("5x2 unpacks 3 chroma pairs");
    assert_eq!(odd_five.u, vec![10, 12, 14]);
    assert_eq!(odd_five.v, vec![11, 13, 15]);

    let trailing = super::yuv420_from_nv12_bytes(vec![1, 2, 3, 4, 5, 6, 99, 99], &[1, 2, 3, 4], 3, 2, 3, 2)
        .expect("trailing luma bytes trim when length exceeds width * height");
    assert_eq!(trailing.y, vec![1, 2, 3, 4, 5, 6]);

    let padded = super::yuv420_from_nv12_bytes(
        vec![
            1, 2, 3, 99, // row 0 + padding
            4, 5, 6, 99, // row 1 + padding
            7, 8, 9, 99, // row 2 + padding
            99, 99, 99, 99,
        ],
        &[10, 11, 12, 13, 20, 21, 22, 23],
        3,
        3,
        4,
        2,
    )
    .expect("even-padded Nv12 texture trims cleanly to odd coded dims");
    assert_eq!(padded.y, vec![1, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert_eq!(padded.y.capacity(), 9);
    assert_eq!(padded.u, vec![10, 12, 20, 22]);
    assert_eq!(padded.v, vec![11, 13, 21, 23]);
    assert_eq!(padded.y_stride, 3);
    assert_eq!(padded.uv_stride, 2);

    assert!(matches!(
        crate::decode::validate_nv12_dimensions(0, 2),
        Err(PlaneError::Dimensions { width: 0, height: 2 })
    ));
    assert!(matches!(
        crate::decode::validate_nv12_dimensions(2, 0),
        Err(PlaneError::Dimensions { width: 2, height: 0 })
    ));
    assert!(crate::decode::validate_nv12_dimensions(2, 2).is_ok());

    assert!(matches!(
        super::yuv420_from_nv12_bytes(vec![], &[], 0, 2, 0, 0),
        Err(PlaneError::Dimensions { width: 0, height: 2 })
    ));
    assert!(matches!(
        super::yuv420_from_nv12_bytes(vec![1; 6], &[1, 2], 3, 2, 3, 1),
        Err(PlaneError::Stride {
            plane: "chroma",
            stride: 2,
            needed: 4,
        })
    ));
    assert!(matches!(
        super::yuv420_from_nv12_bytes(vec![1, 2, 3], &[1, 2, 3, 4], 3, 2, 3, 2),
        Err(PlaneError::Truncated {
            plane: "luma",
            len: 3,
            needed: 6,
        })
    ));
    assert!(matches!(
        super::yuv420_from_nv12_bytes(vec![1; 10], &[1, 2, 3, 4, 5], 5, 2, 5, 3),
        Err(PlaneError::Truncated {
            plane: "chroma",
            len: 5,
            needed: 6,
        })
    ));
}

#[test]
fn plane_readback_error_exposes_gpu_source() {
    use std::error::Error;

    let error = PlaneError::from(acacia_gpu::GpuError::Command("readback failed".into()));
    assert!(matches!(error, PlaneError::Readback(_)));
    assert!(
        error
            .source()
            .and_then(|source| source.downcast_ref::<acacia_gpu::GpuError>())
            .is_some()
    );
}
