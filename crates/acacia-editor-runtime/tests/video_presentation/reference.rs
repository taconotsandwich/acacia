//! CPU reference and failure artifacts for fixture presentation readback.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_gpu::api::TextureFormat;
use acacia_video::VideoFrame;

use super::harness::planes_of;

const ARTIFACT_DIR_ENV: &str = "ACACIA_VIDEO_PRESENTATION_ARTIFACT_DIR";

/// Convert the decoder's planes with the matrices and transfer parameters the
/// shader receives, including the production sampler's linear filtering.
pub(crate) fn cpu_reference(
    frame: &VideoFrame,
    (width, height): (u32, u32),
    sample_transform: [f32; 6],
) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for row in 0..height {
        for column in 0..width {
            let quad = [
                (column as f32 + 0.5) / width as f32,
                (row as f32 + 0.5) / height as f32,
            ];
            let uv = [
                sample_transform[0] * quad[0] + sample_transform[2] * quad[1] + sample_transform[4],
                sample_transform[1] * quad[0] + sample_transform[3] * quad[1] + sample_transform[5],
            ];
            if uv.iter().any(|value| !(0.0..=1.0).contains(value)) {
                pixels.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                pixels.extend_from_slice(&sample_and_convert(frame, uv));
            }
        }
    }
    pixels
}

fn sample_and_convert(frame: &VideoFrame, uv: [f32; 2]) -> [u8; 4] {
    let planes = planes_of(frame);
    let chroma_width = frame.width.div_ceil(2);
    let chroma_height = frame.height.div_ceil(2);
    let samples = [
        sample_plane(&planes.y, planes.y_stride, frame.width, frame.height, uv),
        sample_plane(&planes.u, planes.uv_stride, chroma_width, chroma_height, uv),
        sample_plane(&planes.v, planes.uv_stride, chroma_width, chroma_height, uv),
    ];

    let yuv = frame.color.yuv_conversion_matrix();
    let encoded = std::array::from_fn::<_, 3, _>(|row| {
        (yuv[row] * samples[0]
            + yuv[row + 4] * samples[1]
            + yuv[row + 8] * samples[2]
            + yuv[row + 12])
            .clamp(0.0, 1.0)
    });
    let source_linear =
        encoded.map(|channel| transfer_to_linear(channel, frame.color.src_transfer_function()));
    let gamut = frame.color.gamut_conversion_matrix();
    let output_linear = std::array::from_fn::<_, 3, _>(|row| {
        (gamut[row] * source_linear[0]
            + gamut[row + 3] * source_linear[1]
            + gamut[row + 6] * source_linear[2])
            .clamp(0.0, 1.0)
    });
    let output = output_linear.map(linear_to_srgb).map(to_unorm8);
    [output[0], output[1], output[2], u8::MAX]
}

fn sample_plane(data: &[u8], stride: usize, width: u32, height: u32, [u, v]: [f32; 2]) -> f32 {
    let x = u * width as f32 - 0.5;
    let y = v * height as f32 - 0.5;
    let x0 = x.floor() as i64;
    let y0 = y.floor() as i64;
    let tx = x - x.floor();
    let ty = y - y.floor();
    let at = |column: i64, row: i64| {
        let column = column.clamp(0, i64::from(width) - 1) as usize;
        let row = row.clamp(0, i64::from(height) - 1) as usize;
        f32::from(data[row * stride + column]) / 255.0
    };
    let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1, y0) * tx;
    let bottom = at(x0, y0 + 1) * (1.0 - tx) + at(x0 + 1, y0 + 1) * tx;
    top * (1.0 - ty) + bottom * ty
}

fn transfer_to_linear(value: f32, [a, b, gamma, slope]: [f32; 4]) -> f32 {
    if value < slope * b {
        value / slope
    } else {
        ((value + (a - 1.0)) / a).max(0.0).powf(gamma)
    }
}

fn linear_to_srgb(value: f32) -> f32 {
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.max(0.0).powf(1.0 / 2.4) - 0.055
    }
}

fn to_unorm8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub(crate) fn assert_pixels_match(
    case: &str,
    format: TextureFormat,
    actual: &[u8],
    expected: &[u8],
    dimensions: (u32, u32),
    tolerance: u8,
) -> u8 {
    assert_eq!(actual.len(), expected.len(), "{case} {format:?}");
    let mut per_channel = [0u8; 4];
    for (index, (got, want)) in actual.iter().zip(expected).enumerate() {
        let channel = index % 4;
        per_channel[channel] = per_channel[channel].max(got.abs_diff(*want));
    }
    let maximum = per_channel.into_iter().max().unwrap_or_default();
    eprintln!(
        "video presentation measurement: case={case} format={format:?} max_rgba={per_channel:?}"
    );
    if maximum <= tolerance {
        return maximum;
    }

    let (byte_index, (got, want)) = actual
        .iter()
        .zip(expected)
        .enumerate()
        .find(|(_, (got, want))| got.abs_diff(**want) > tolerance)
        .expect("the measured maximum exceeded the tolerance");
    let pixel = byte_index / 4;
    let channel = byte_index % 4;
    let artifact = write_failure_image(case, format, actual, dimensions)
        .map(|path| format!("readback written to {}", path.display()))
        .unwrap_or_else(|error| format!("could not write readback: {error}"));
    panic!(
        "{case} {format:?} pixel {pixel} channel {channel}: presented {}, reference {}; \
         max RGBA difference {per_channel:?}, tolerance {tolerance}; {artifact}",
        *got, *want,
    );
}

fn write_failure_image(
    case: &str,
    format: TextureFormat,
    pixels: &[u8],
    (width, height): (u32, u32),
) -> Result<PathBuf, String> {
    let directory = std::env::var_os(ARTIFACT_DIR_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_TARGET_TMPDIR")).join("video-presentation"));
    fs::create_dir_all(&directory)
        .map_err(|error| format!("create {}: {error}", directory.display()))?;
    let path = directory.join(format!(
        "{}-{}-actual.png",
        slug(case),
        slug(&format!("{format:?}"))
    ));
    image::save_buffer(&path, pixels, width, height, image::ColorType::Rgba8)
        .map_err(|error| format!("write {}: {error}", path.display()))?;
    Ok(path)
}

fn slug(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}
