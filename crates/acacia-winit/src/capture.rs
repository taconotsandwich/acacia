//! Headless frame capture.
//!
//! Renders to the window as usual, then copies a chosen frame's swapchain
//! texture back to the CPU and writes it out as a PNG before exiting. Capture
//! is driven entirely by environment variables so automated runs can produce a
//! deterministic screenshot without driving the desktop:
//!
//! - `ACACIA_CAPTURE_PATH` — output PNG path. Its presence enables capture.
//! - `ACACIA_CAPTURE_FRAME` — 0-based frame index to capture (default 30),
//!   giving asset streaming a few frames to settle before the grab.
//!
//! Copying a presented frame requires the surface to carry `COPY_SRC` usage,
//! which the event loop requests (via [`acacia_gpu::surface::Surface::new_with_usage`])
//! only when capture is enabled, leaving the normal present path untouched.

use std::path::{Path, PathBuf};

use acacia_gpu::device::GpuDevice;

#[derive(Debug, thiserror::Error)]
enum CaptureError {
    #[error("capture target has zero size")]
    EmptyTarget,
    #[error("device poll failed while mapping the capture buffer")]
    Poll,
    #[error("failed to map the capture staging buffer")]
    Map,
    #[error("readback buffer is shorter than the target requires")]
    ShortBuffer,
    #[error("unsupported swapchain format for capture: {0:?}")]
    UnsupportedFormat(wgpu::TextureFormat),
    #[error("io error writing capture: {0}")]
    Io(#[source] std::io::Error),
    #[error("png encode error: {0}")]
    Png(#[source] png::EncodingError),
}

/// One-shot screenshot of a presented frame, configured from the environment.
pub struct FrameCapture {
    path: PathBuf,
    target_frame: u64,
    frame: u64,
    done: bool,
}

impl FrameCapture {
    /// Builds a capture from the environment, or `None` when capture is off
    /// (i.e. `ACACIA_CAPTURE_PATH` is unset).
    pub fn from_env() -> Option<Self> {
        let path = std::env::var_os("ACACIA_CAPTURE_PATH")?;
        let target_frame = std::env::var("ACACIA_CAPTURE_FRAME")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(30);
        Some(Self {
            path: PathBuf::from(path),
            target_frame,
            frame: 0,
            done: false,
        })
    }

    /// Advances the frame counter and, on the target frame, writes the PNG.
    /// Returns `true` once the capture is complete, signalling the caller to
    /// exit. Call once per presented frame, after the scene has been rendered
    /// into `texture` and before `present()`.
    pub fn on_frame(&mut self, gpu: &GpuDevice, texture: &wgpu::Texture) -> bool {
        if self.done {
            return true;
        }
        let current = self.frame;
        self.frame += 1;
        if current < self.target_frame {
            return false;
        }
        match self.capture(gpu, texture) {
            Ok(()) => eprintln!(
                "acacia: captured frame {current} to {}",
                self.path.display()
            ),
            Err(err) => eprintln!("acacia: frame capture failed: {err}"),
        }
        self.done = true;
        true
    }

    fn capture(&self, gpu: &GpuDevice, texture: &wgpu::Texture) -> Result<(), CaptureError> {
        let width = texture.width();
        let height = texture.height();
        let format = texture.format();
        if width == 0 || height == 0 {
            return Err(CaptureError::EmptyTarget);
        }

        let bytes_per_row = padded_bytes_per_row(width);
        let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("acacia_frame_capture_staging"),
            size: bytes_per_row as u64 * height as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("acacia_frame_capture"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        gpu.submit(encoder.finish());

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        gpu.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|_| CaptureError::Poll)?;
        rx.recv()
            .map_err(|_| CaptureError::Poll)?
            .map_err(|_| CaptureError::Map)?;

        let rgba = {
            let data = slice.get_mapped_range();
            pack_rgba(&data, width, height, bytes_per_row, format)?
        };
        staging.unmap();

        write_png(&self.path, width, height, &rgba)
    }
}

/// Rounds the tight row stride (4 bytes/texel) up to wgpu's required
/// `copy_texture_to_buffer` row alignment.
fn padded_bytes_per_row(width: u32) -> u32 {
    let unpadded = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    unpadded.div_ceil(align) * align
}

/// Converts the mapped, row-padded readback bytes into a tightly packed RGBA8
/// image, swizzling BGRA source formats to RGBA. The `*Srgb` and linear 8-bit
/// formats share a byte layout, so only the channel order differs.
fn pack_rgba(
    data: &[u8],
    width: u32,
    height: u32,
    bytes_per_row: u32,
    format: wgpu::TextureFormat,
) -> Result<Vec<u8>, CaptureError> {
    let swizzle_bgra = match format {
        wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Bgra8Unorm => true,
        wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Rgba8Unorm => false,
        other => return Err(CaptureError::UnsupportedFormat(other)),
    };

    let width = width as usize;
    let height = height as usize;
    let bytes_per_row = bytes_per_row as usize;
    let row_bytes = width * 4;
    if data.len() < bytes_per_row * height {
        return Err(CaptureError::ShortBuffer);
    }

    let mut out = Vec::with_capacity(row_bytes * height);
    for row in 0..height {
        let start = row * bytes_per_row;
        let row_px = &data[start..start + row_bytes];
        if swizzle_bgra {
            for px in row_px.chunks_exact(4) {
                out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
        } else {
            out.extend_from_slice(row_px);
        }
    }
    Ok(out)
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), CaptureError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(CaptureError::Io)?;
        }
    }
    let file = std::fs::File::create(path).map_err(CaptureError::Io)?;
    let writer = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(CaptureError::Png)?;
    writer.write_image_data(rgba).map_err(CaptureError::Png)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_row_is_256_aligned() {
        assert_eq!(padded_bytes_per_row(1), 256);
        assert_eq!(padded_bytes_per_row(64), 256);
        assert_eq!(padded_bytes_per_row(65), 512);
        assert_eq!(padded_bytes_per_row(256), 1024);
    }

    #[test]
    fn pack_rgba_strips_row_padding() {
        // 2x2 RGBA, padded to a 12-byte stride (real strides are 256-aligned;
        // a small stride keeps the fixture readable).
        let width = 2;
        let height = 2;
        let stride = 12;
        let mut data = vec![0u8; stride * height as usize];
        // row 0
        data[0..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        // row 1
        data[stride..stride + 8].copy_from_slice(&[9, 10, 11, 12, 13, 14, 15, 16]);

        let out = pack_rgba(
            &data,
            width,
            height,
            stride as u32,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        )
        .unwrap();
        assert_eq!(
            out,
            vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
        );
    }

    #[test]
    fn pack_rgba_swizzles_bgra_to_rgba() {
        let width = 1;
        let height = 1;
        let stride = 4;
        // BGRA source pixel: B=10 G=20 R=30 A=40 -> RGBA 30,20,10,40.
        let data = vec![10u8, 20, 30, 40];
        let out = pack_rgba(
            &data,
            width,
            height,
            stride,
            wgpu::TextureFormat::Bgra8UnormSrgb,
        )
        .unwrap();
        assert_eq!(out, vec![30, 20, 10, 40]);
    }

    #[test]
    fn pack_rgba_rejects_unsupported_format() {
        let err = pack_rgba(&[0; 16], 1, 1, 4, wgpu::TextureFormat::Rgba16Float);
        assert!(matches!(err, Err(CaptureError::UnsupportedFormat(_))));
    }

    #[test]
    fn pack_rgba_rejects_short_buffer() {
        let err = pack_rgba(&[0; 3], 1, 1, 4, wgpu::TextureFormat::Rgba8Unorm);
        assert!(matches!(err, Err(CaptureError::ShortBuffer)));
    }
}
