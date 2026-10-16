use acacia_gpu::api::{
    BufferDescriptor, CommandEncoderDescriptor, TexelCopyTextureInfo, TextureDescriptor,
};
use acacia_gpu::{
    test_helpers::try_init_gpu, BufferUsages, Extent3d, Origin3d, TexelCopyBufferLayout,
    TextureAspect, TextureDimension, TextureFormat, TextureUsages,
};

#[test]
fn gpu_only_writes_are_counted_as_staged_transfers() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };
    let backend = gpu.backend().name.clone();
    let buffer = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("counted write target"),
            size: 256,
            usage: BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
        })
        .expect("write target buffer");
    let texture = gpu
        .create_texture(&TextureDescriptor {
            label: Some("counted write texture"),
            size: Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::COPY_DST,
            view_formats: &[],
        })
        .expect("write target texture");
    gpu.poll_wait().expect("settle resource creation");

    let before = gpu.transfer_statistics();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("two counted buffer writes"),
    });
    encoder.write_buffer(&buffer, 0, &[1; 16]);
    encoder.write_buffer(&buffer, 64, &[2; 48]);
    gpu.submit(encoder.finish()).expect("submit buffer writes");
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &[7; 64],
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(16),
            rows_per_image: Some(4),
        },
        Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
    )
    .expect("submit texture write");
    gpu.poll_wait().expect("wait for counted writes");
    let counted = gpu.transfer_statistics().since(before);

    assert_eq!(counted.staged_buffer_writes, 2, "{backend}: {counted:?}");
    assert_eq!(counted.staged_buffer_bytes, 64, "{backend}: {counted:?}");
    assert_eq!(counted.direct_buffer_writes, 0, "{backend}: {counted:?}");
    assert_eq!(counted.direct_buffer_bytes, 0, "{backend}: {counted:?}");
    assert_eq!(counted.staged_texture_writes, 1, "{backend}: {counted:?}");
    assert_eq!(counted.staged_texture_bytes, 64, "{backend}: {counted:?}");
    assert!(
        (1..=3).contains(&counted.staging_allocations),
        "{backend}: each write is carried by fresh or packed staging: {counted:?}"
    );
    assert!(
        counted.staging_allocation_bytes >= 128,
        "{backend}: staging holds every written byte: {counted:?}"
    );
}
