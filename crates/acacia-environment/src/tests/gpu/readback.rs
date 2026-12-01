use super::*;

use acacia_gpu::api::{CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo};
use acacia_rhi::{BufferDataLayout, BufferDescriptor, BufferUsages, Origin3d, TextureAspect, TextureFormat};

pub(super) fn read_texture_rgba(gpu: &GpuDevice, texture: &Texture, mip_level: u32, size: Extent3d) -> Vec<Vec4> {
    let texel_bytes = match texture.format() {
        TextureFormat::Rgba16Float => 8,
        TextureFormat::Rgba32Float => 16,
        format => panic!("unsupported environment readback format {format:?}"),
    };
    let bytes = read_texture_bytes(gpu, texture, mip_level, size, texel_bytes);
    bytes
        .chunks_exact(texel_bytes as usize)
        .map(|texel| {
            let values = if texel_bytes == 16 {
                bytemuck::cast::<[u8; 16], [f32; 4]>(texel.try_into().unwrap())
            } else {
                bytemuck::cast::<[u8; 8], [u16; 4]>(texel.try_into().unwrap())
                    .map(|bits| half::f16::from_bits(bits).to_f32())
            };
            Vec4::from_array(values)
        })
        .collect()
}

pub(crate) fn read_texture_bytes(
    gpu: &GpuDevice,
    texture: &Texture,
    mip_level: u32,
    size: Extent3d,
    texel_bytes: u32,
) -> Vec<u8> {
    let row_bytes = (size.width * texel_bytes).div_ceil(256) * 256;
    let staging = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "environment readback",
            u64::from(row_bytes * size.height * size.depth_or_array_layers),
            BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        ))
        .expect("readback buffer");
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: Some(size.height),
            },
        },
        size,
    );
    let submission = gpu.submit(encoder.finish()).expect("copy the texture");
    let bytes = pollster::block_on(gpu.read_buffer(&staging, 0..staging.size(), Some(submission)))
        .expect("read the texture back");
    bytes
        .chunks_exact(row_bytes as usize)
        .flat_map(|row| row[..(size.width * texel_bytes) as usize].iter().copied())
        .collect()
}
