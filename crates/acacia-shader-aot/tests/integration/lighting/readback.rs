//! Row-packed bytes from a texture region, without GPU row padding.

use acacia_gpu::{COPY_BYTES_PER_ROW_ALIGNMENT, GpuDevice, api};

pub(crate) fn texture_bytes(
    gpu: &GpuDevice,
    texture: &api::Texture,
    mip: u32,
    origin: api::Origin3d,
    size: api::Extent3d,
    texel_bytes: u32,
) -> Vec<u8> {
    let row = size.width * texel_bytes;
    let padded = row.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu
        .create_buffer(&api::BufferDescriptor {
            label: Some("lighting_texture_readback"),
            size: u64::from(padded * size.height * size.depth_or_array_layers),
            usage: api::BufferUsages::MAP_READ | api::BufferUsages::COPY_DST,
        })
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
        label: Some("lighting_texture_readback"),
    });
    encoder.copy_texture_to_buffer(
        api::TexelCopyTextureInfo {
            texture,
            mip_level: mip,
            origin,
            aspect: api::TextureAspect::All,
        },
        api::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(size.height),
            },
        },
        size,
    );
    let after = gpu.submit(encoder.finish()).unwrap();
    let bytes =
        pollster::block_on(gpu.read_buffer(&buffer, 0..buffer.size(), Some(after))).unwrap();
    bytes
        .chunks(padded as usize)
        .flat_map(|line| line[..row as usize].iter().copied())
        .collect()
}
