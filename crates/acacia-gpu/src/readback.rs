#[cfg(feature = "compute")]
mod registry;
#[cfg(feature = "compute")]
pub use registry::{ReadbackHandle, ReadbackRegistry, ReadbackRequest, ReadbackStatus};

use crate::api::{
    BufferDescriptor, CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo, Texture,
};
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::{
    BufferUsages, Extent3d, Origin3d, TexelCopyBufferLayout, TextureAspect,
    COPY_BYTES_PER_ROW_ALIGNMENT,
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
    let padded_row_bytes =
        row_bytes.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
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
    let (row_bytes, padded_row_bytes) = (row_bytes as usize, padded_row_bytes as usize);
    gpu.map_buffer(
        &staging,
        0..staging.size(),
        Some(submission),
        |rows: &[u8]| {
            if padded_row_bytes == row_stride {
                out[..rows.len()].copy_from_slice(rows);
                return;
            }
            for (source, target) in rows
                .chunks_exact(padded_row_bytes)
                .zip(out.chunks_mut(row_stride))
            {
                target[..row_bytes].copy_from_slice(&source[..row_bytes]);
            }
        },
    )
    .await
}
