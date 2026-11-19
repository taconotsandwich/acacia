use rav1d::include::dav1d::headers;

use crate::decode::av1::decoder::color_matrix;
use crate::decode::{ColorMatrix, ColorRange, FrameColor, VideoError, Yuv420Planes};

#[test]
fn explicit_matrices_are_never_treated_as_unspecified() {
    for (width, height) in [(64, 64), (1920, 1080)] {
        assert_eq!(
            color_matrix(headers::DAV1D_MC_BT709, width, height).unwrap(),
            ColorMatrix::Bt709
        );
        assert_eq!(
            color_matrix(headers::DAV1D_MC_BT601, width, height).unwrap(),
            ColorMatrix::Bt601
        );
        for matrix in [
            headers::DAV1D_MC_BT2020_NCL,
            headers::DAV1D_MC_BT2020_CL,
            headers::DAV1D_MC_FCC,
            headers::DAV1D_MC_SMPTE240,
            headers::DAV1D_MC_IDENTITY,
        ] {
            assert!(matches!(
                color_matrix(matrix, width, height),
                Err(VideoError::Unsupported(_))
            ));
        }
    }
    assert_eq!(
        color_matrix(headers::DAV1D_MC_UNKNOWN, 64, 64).unwrap(),
        ColorMatrix::Bt601
    );
    assert_eq!(
        color_matrix(headers::DAV1D_MC_UNKNOWN, 1920, 1080).unwrap(),
        ColorMatrix::Bt709
    );
}

#[test]
fn signaled_supported_matrices_match_independent_luma_equations() {
    // Recover R/B from Kr/Kb and solve Y = Kr*R + Kg*G + Kb*B.
    // Expected colors do not read the engine's coefficient table.
    for (signal, kr, kb) in [
        (headers::DAV1D_MC_BT709, 0.2126_f64, 0.0722_f64),
        (headers::DAV1D_MC_BT601, 0.299, 0.114),
    ] {
        for range in [ColorRange::Limited, ColorRange::Full] {
            let color = FrameColor {
                matrix: color_matrix(signal, 64, 64).unwrap(),
                range,
                ..FrameColor::default()
            };
            for (y, cb, cr) in [
                (16, 128, 128),
                (235, 128, 128),
                (90, 160, 180),
                (170, 80, 100),
            ] {
                let (luma, u, v) = match range {
                    ColorRange::Limited => (
                        (f64::from(y) - 16.0) / 219.0,
                        (f64::from(cb) - 128.0) / 224.0,
                        (f64::from(cr) - 128.0) / 224.0,
                    ),
                    ColorRange::Full => (
                        f64::from(y) / 255.0,
                        (f64::from(cb) - 128.0) / 255.0,
                        (f64::from(cr) - 128.0) / 255.0,
                    ),
                };
                let red = luma + 2.0 * (1.0 - kr) * v;
                let blue = luma + 2.0 * (1.0 - kb) * u;
                let green = (luma - kr * red - kb * blue) / (1.0 - kr - kb);
                let expected =
                    [red, green, blue].map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8);
                let planes = Yuv420Planes {
                    y: vec![y; 4],
                    u: vec![cb],
                    v: vec![cr],
                    y_stride: 2,
                    uv_stride: 1,
                };
                let actual = crate::decode::convert::yuv420_to_rgba8(&planes, 2, 2, color).unwrap();
                for channel in 0..3 {
                    assert!(
                        actual[channel].abs_diff(expected[channel]) <= 1,
                        "{color:?}: {actual:?} vs {expected:?}"
                    );
                }
                let matrix = color.yuv_conversion_matrix();
                for channel in 0..3 {
                    let rgb = matrix[channel] * f32::from(y) / 255.0
                        + matrix[4 + channel] * f32::from(cb) / 255.0
                        + matrix[8 + channel] * f32::from(cr) / 255.0
                        + matrix[12 + channel];
                    let actual = (rgb.clamp(0.0, 1.0) * 255.0).round() as u8;
                    assert!(actual.abs_diff(expected[channel]) <= 1);
                }
            }
        }
    }
}
