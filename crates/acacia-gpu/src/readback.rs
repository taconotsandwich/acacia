#[cfg(feature = "compute")]
mod registry;
#[cfg(feature = "compute")]
pub use registry::{ReadbackHandle, ReadbackRegistry, ReadbackRequest, ReadbackStatus};

use crate::api::{
    BufferDescriptor, CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo, Texture,
};
use crate::device::GpuDevice;
use crate::{
    BufferUsages, Extent3d, Origin3d, TexelCopyBufferLayout, TextureAspect,
    COPY_BYTES_PER_ROW_ALIGNMENT,
};

pub async fn read_texture_rgba8(
    gpu: &GpuDevice,
    texture: &Texture,
    width: u32,
    height: u32,
) -> Vec<u8> {
    const BYTES_PER_PIXEL: u32 = 4;
    let row_bytes = width * BYTES_PER_PIXEL;
    let padded_row_bytes =
        row_bytes.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let staging = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("read texture rgba8"),
            size: u64::from(padded_row_bytes) * u64::from(height),
            usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
        })
        .expect("create texture readback buffer");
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
    let submission = gpu
        .submit(encoder.finish())
        .expect("submit texture readback");
    let bytes = gpu
        .read_buffer(
            &staging,
            0..u64::from(padded_row_bytes) * u64::from(height),
            Some(submission),
        )
        .await
        .expect("read texture staging buffer");
    let mut result = Vec::with_capacity((row_bytes * height) as usize);
    for row in 0..height as usize {
        let start = row * padded_row_bytes as usize;
        result.extend_from_slice(&bytes[start..start + row_bytes as usize]);
    }
    result
}
