use acacia_gpu::api::{
    BufferDescriptor, CommandEncoderDescriptor, TexelCopyTextureInfo, TextureDescriptor,
};
use acacia_gpu::{
    BufferUsages, Extent3d, GpuDevice, Origin3d, TexelCopyBufferLayout, TextureAspect,
    TextureDimension, TextureFormat, TextureUsages,
    test_helpers::{gpu_test_graphics_config, try_init_gpu, validate_gpu_test_adapter},
};

/// Counters belong to a device, and the shared test device also counts the
/// writes of every test running beside this one.
fn counting_device() -> Option<GpuDevice> {
    try_init_gpu()?;
    let device = GpuDevice::new_with_config(&gpu_test_graphics_config())
        .and_then(validate_gpu_test_adapter)
        .expect("the test adapter opens a second device");
    Some(device)
}

#[test]
fn writes_behind_an_earlier_reader_are_counted_as_staged_transfers() {
    let Some(gpu) = counting_device() else {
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
    let earlier = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("earlier reader target"),
            size: 256,
            usage: BufferUsages::COPY_DST,
        })
        .expect("earlier reader target buffer");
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
    // The copy reads the written bytes first, so the writes must wait for it
    // on the GPU whatever memory the buffer is in.
    encoder.copy_buffer_to_buffer(&buffer, 0, &earlier, 0, 256);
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
