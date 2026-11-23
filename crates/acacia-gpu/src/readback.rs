mod registry;
pub use registry::{ReadbackHandle, ReadbackRegistry, ReadbackRequest, ReadbackStatus};

use crate::api::{
    Buffer, BufferDescriptor, CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo,
    Texture,
};
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::{
    BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, Extent3d, Origin3d, SubmissionId,
    TexelCopyBufferLayout, TextureAspect,
};

const BYTES_PER_PIXEL: u32 = 4;

pub async fn read_texture_rgba8(
    gpu: &GpuDevice,
    texture: &Texture,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let row_bytes = (width * BYTES_PER_PIXEL) as usize;
    let mut result = vec![0; row_bytes * height as usize];
    read_texture_rgba8_into(gpu, texture, width, height, &mut result, row_bytes)
        .await
        .expect("read texture rgba8");
    result
}

/// Read an RGBA8 texture into `out`, placing row `n` of `width` pixels at
/// byte `n * row_stride`. The rows are copied once, from the mapped staging
/// buffer into `out`.
pub async fn read_texture_rgba8_into(
    gpu: &GpuDevice,
    texture: &Texture,
    width: u32,
    height: u32,
    out: &mut [u8],
    row_stride: usize,
) -> Result<(), GpuError> {
    let row_bytes = width * BYTES_PER_PIXEL;
    if row_stride < row_bytes as usize || out.len() < row_stride * height as usize {
        return Err(GpuError::Command(format!(
            "a {width}x{height} RGBA8 readback needs rows of at least {row_bytes} bytes and \
             {row_stride} x {height} bytes in all, found a {}-byte destination",
            out.len()
        )));
    }
    TextureCopy::submit(gpu, texture, width, height)?
        .read_into(gpu, out, row_stride, false)
        .await
}

/// A copy of a texture of four bytes per pixel in a mappable staging buffer,
/// its rows padded to [`COPY_BYTES_PER_ROW_ALIGNMENT`]. The copy is encoded
/// and submitted when this is made, so whatever the caller does with the
/// texture next, such as presenting it, comes after the copy; reading waits
/// for that submission.
pub(crate) struct TextureCopy {
    staging: Buffer,
    submission: SubmissionId,
    width: u32,
    height: u32,
}

impl TextureCopy {
    /// Encode and submit a copy of `width` x `height` pixels from the origin
    /// of the first mip of `texture`.
    pub(crate) fn submit(
        gpu: &GpuDevice,
        texture: &Texture,
        width: u32,
        height: u32,
    ) -> Result<Self, GpuError> {
        let padded_row_bytes = padded_row_bytes(width);
        let staging = gpu.create_buffer(&BufferDescriptor {
            label: Some("read texture rgba8"),
            size: u64::from(padded_row_bytes) * u64::from(height),
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        })?;
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("read texture rgba8"),
        });
        encoder.copy_texture_to_buffer(
            TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            TexelCopyBufferInfo {
                buffer: &staging,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_bytes),
                    rows_per_image: Some(height),
                },
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let submission = gpu.submit(encoder.finish())?;
        Ok(Self {
            staging,
            submission,
            width,
            height,
        })
    }

    pub(crate) fn width(&self) -> u32 {
        self.width
    }

    pub(crate) fn height(&self) -> u32 {
        self.height
    }

    /// Wait for the copy, then write its row `n` at byte `n * row_stride` of
    /// `out`, which holds at least `height` such rows. `swap_red_blue` swaps
    /// the first and third byte of every pixel, which turns BGRA8 into RGBA8.
    pub(crate) async fn read_into(
        &self,
        gpu: &GpuDevice,
        out: &mut [u8],
        row_stride: usize,
        swap_red_blue: bool,
    ) -> Result<(), GpuError> {
        let row_bytes = (self.width * BYTES_PER_PIXEL) as usize;
        let padded_row_bytes = padded_row_bytes(self.width) as usize;
        gpu.map_buffer(
            &self.staging,
            0..self.staging.size(),
            Some(self.submission),
            |rows: &[u8]| {
                unpad_rows(
                    rows,
                    padded_row_bytes,
                    row_bytes,
                    out,
                    row_stride,
                    swap_red_blue,
                );
            },
        )
        .await
    }
}

/// The bytes a copied row of `width` pixels takes in a staging buffer.
fn padded_row_bytes(width: u32) -> u32 {
    (width * BYTES_PER_PIXEL).div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT
}

/// Copy the first `row_bytes` of each `padded_row_bytes`-long row of `rows`
/// to `out`, `row_stride` bytes apart, swapping the first and third byte of
/// every pixel when `swap_red_blue` is set.
fn unpad_rows(
    rows: &[u8],
    padded_row_bytes: usize,
    row_bytes: usize,
    out: &mut [u8],
    row_stride: usize,
    swap_red_blue: bool,
) {
    if padded_row_bytes == row_stride && !swap_red_blue {
        out[..rows.len()].copy_from_slice(rows);
        return;
    }
    for (source, target) in rows
        .chunks_exact(padded_row_bytes)
        .zip(out.chunks_mut(row_stride))
    {
        let target = &mut target[..row_bytes];
        target.copy_from_slice(&source[..row_bytes]);
        if swap_red_blue {
            for pixel in target.as_chunks_mut::<{ BYTES_PER_PIXEL as usize }>().0 {
                pixel.swap(0, 2);
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/readback/mod.rs"]
mod tests;
