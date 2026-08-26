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

fn convert(
    planes: &Yuv420Planes,
    width: u32,
    height: u32,
    matrix: ColorMatrix,
    range: ColorRange,
) -> Vec<u8> {
    yuv420_to_rgba8(planes, width, height, matrix, range).expect("planes describe a whole frame")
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
    let pixels: Vec<&[u8]> = rgba.chunks_exact(4).collect();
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
    assert!(yuv420_to_rgba8(&source, 2, 2, ColorMatrix::Bt709, ColorRange::Full).is_ok());
}

#[test]
fn a_short_plane_is_rejected_rather_than_read_past() {
    let mut source = flat(128, NEUTRAL, NEUTRAL, 2, 2);
    source.y.pop();
    assert_eq!(
        yuv420_to_rgba8(&source, 2, 2, ColorMatrix::Bt709, ColorRange::Full),
        Err(PlaneError::Truncated {
            plane: "luma",
            len: 3,
            needed: 4,
        })
    );
}

#[test]
fn a_stride_narrower_than_the_row_is_rejected() {
    let mut source = flat(128, NEUTRAL, NEUTRAL, 2, 2);
    source.y_stride = 1;
    assert_eq!(
        yuv420_to_rgba8(&source, 2, 2, ColorMatrix::Bt709, ColorRange::Full),
        Err(PlaneError::Stride {
            plane: "luma",
            stride: 1,
            needed: 2,
        })
    );
}

#[test]
fn zero_dimensions_are_rejected() {
    let source = flat(128, NEUTRAL, NEUTRAL, 2, 2);
    assert_eq!(
        yuv420_to_rgba8(&source, 0, 2, ColorMatrix::Bt709, ColorRange::Full),
        Err(PlaneError::Dimensions {
            width: 0,
            height: 2,
        })
    );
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
    let (y, u, v) = (
        f32::from(luma) / 255.0,
        f32::from(cb) / 255.0,
        f32::from(cr) / 255.0,
    );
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
