use super::*;

fn check_volume_upload(gpu: &GpuDevice) {
    for (size, detail) in [(BASE_SIZE, false), (DETAIL_SIZE, true)] {
        let expected = volume(size, detail);
        let texture = upload_volume(gpu, size, &expected).unwrap();
        let view = texture.create_view(&acacia_rhi::TextureViewDescriptor {
            dimension: Some(acacia_rhi::TextureViewDimension::D3),
            ..Default::default()
        });
        let row_bytes = (size * 4).div_ceil(256) * 256;
        let staging = gpu
            .create_buffer(&acacia_rhi::BufferDescriptor::labeled(
                "cloud noise readback",
                u64::from(row_bytes) * u64::from(size).pow(2),
                acacia_rhi::BufferUsages::COPY_DST | acacia_rhi::BufferUsages::MAP_READ,
            ))
            .unwrap();
        let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
            label: Some("cloud noise readback"),
        });
        encoder.copy_texture_to_buffer(
            api::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            api::TexelCopyBufferInfo {
                buffer: &staging,
                layout: acacia_rhi::BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(row_bytes),
                    rows_per_image: Some(size),
                },
            },
            acacia_rhi::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: size,
            },
        );
        let submission = gpu.submit(encoder.finish()).unwrap();
        pollster::block_on(gpu.map_buffer(&staging, 0..staging.size(), Some(submission), |actual| {
            let rows = actual.chunks_exact(row_bytes as usize);
            for (actual, expected) in rows.zip(expected.chunks_exact((size * 4) as usize)) {
                assert_eq!(&actual[..expected.len()], expected);
            }
        }))
        .unwrap();
        drop(view);
    }
}

#[test]
fn portable_cloud_noise_volumes_preserve_all_slices() {
    let config = acacia_gpu::GraphicsConfig {
        backend: acacia_core::GraphicsBackendPreference::Wgpu,
        ..acacia_gpu_test_support::gpu_test_graphics_config()
    };
    let Some(gpu) = acacia_gpu_test_support::gpu_or_skip(GpuDevice::new_with_config(&config)) else {
        return;
    };
    check_volume_upload(&gpu);
}

#[test]
fn cloud_noise_volumes_preserve_all_slices() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    check_volume_upload(&gpu);
}
