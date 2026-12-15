use acacia_gpu::GpuDevice;
use acacia_gpu::api::{CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo};
use acacia_rhi::{
    BufferDataLayout, BufferDescriptor, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, Extent3d, Origin3d, TextureAspect,
};

pub(crate) fn read_hdr(gpu: &GpuDevice, texture: &acacia_gpu::api::Texture, width: u32, height: u32) -> Vec<[u16; 4]> {
    let row_bytes = width * 8;
    let padded = row_bytes.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "capture_hdr_readback",
            u64::from(padded) * u64::from(height),
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("capture_hdr_readback"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &buffer,
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let submission = gpu.submit(encoder.finish()).unwrap();
    let mut pixels = Vec::new();
    pollster::block_on(
        gpu.map_buffer(&buffer, 0..buffer.size(), Some(submission), |bytes: &[u8]| {
            for row in bytes.chunks_exact(padded as usize) {
                for pixel in row[..row_bytes as usize].as_chunks::<8>().0 {
                    pixels.push(std::array::from_fn(|channel| {
                        u16::from_le_bytes([pixel[channel * 2], pixel[channel * 2 + 1]])
                    }));
                }
            }
        }),
    )
    .unwrap();
    pixels
}
