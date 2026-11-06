use std::collections::HashSet;

use acacia_gpu::api::{
    BufferDescriptor as ApiBufferDescriptor, BufferInitDescriptor, CommandEncoderDescriptor,
    RenderPassColorAttachment, RenderPassDescriptor,
};
use acacia_gpu::{
    BufferDescriptor, BufferStore, BufferUsages, Color, Extent3d, GpuDevice, GpuError, LoadOp,
    MemoryIntent, Operations, StoreOp, TextureDescriptor, TextureDimension, TextureFormat,
    TexturePool, TextureStore, TextureUsages, read_texture_rgba8,
    test_helpers::{gpu_test_graphics_config, try_init_gpu, validate_gpu_test_adapter},
};

fn texture_descriptor(
    label: &'static str,
    width: u32,
    height: u32,
    usage: TextureUsages,
) -> TextureDescriptor<'static> {
    TextureDescriptor {
        label,
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8Unorm,
        usage,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
    }
}

#[test]
fn gpu_device_new_returns_result_without_panicking() {
    match GpuDevice::new_with_config(&gpu_test_graphics_config()) {
        Ok(device) => {
            let device =
                validate_gpu_test_adapter(device).expect("selected test adapter must match policy");
            assert!(!device.is_device_lost());
        }
        Err(GpuError::NoAdapter(failure)) => eprintln!("no adapter: {failure}"),
        Err(error) => eprintln!("GPU initialization failed without panicking: {error}"),
    }
}

#[test]
fn headless_buffer_write_and_readback_roundtrip() {
    let Some(gpu) = try_init_gpu() else { return };
    let expected = [1_u32, 2, 3, 4];
    let buffer = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("phase gate readback"),
            contents: bytemuck::cast_slice(&expected),
            usage: BufferUsages::COPY_SRC,
        })
        .expect("create initialized buffer");

    let bytes =
        pollster::block_on(gpu.read_buffer(&buffer, 0..16, None)).expect("read initialized buffer");
    assert_eq!(bytemuck::cast_slice::<u8, u32>(&bytes), expected);
}

#[test]
fn mapped_staging_buffer_reads_without_a_second_copy() {
    let Some(gpu) = try_init_gpu() else { return };
    let expected = [5_u32, 6, 7, 8];
    let source = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("phase gate mapped source"),
            contents: bytemuck::cast_slice(&expected),
            usage: BufferUsages::COPY_SRC,
        })
        .expect("create mapped readback source");
    let staging = gpu
        .create_buffer_with_memory(
            &ApiBufferDescriptor {
                label: Some("phase gate mapped staging"),
                size: 16,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            },
            Some(MemoryIntent::CpuReadback),
        )
        .expect("create mapped staging buffer");
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("phase gate mapped copy"),
    });
    encoder.copy_buffer_to_buffer(&source, 0, &staging, 0, 16);
    let submission = gpu.submit(encoder.finish()).expect("submit mapped copy");

    let bytes = pollster::block_on(gpu.read_buffer(&staging, 0..16, Some(submission)))
        .expect("read mapped staging buffer");
    assert_eq!(bytemuck::cast_slice::<u8, u32>(&bytes), expected);
}

#[test]
fn mapped_staging_buffer_is_visited_once_in_place() {
    let Some(gpu) = try_init_gpu() else { return };
    let expected = [13_u32, 14, 15, 16];
    let source = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("visited staging source"),
            contents: bytemuck::cast_slice(&expected),
            usage: BufferUsages::COPY_SRC,
        })
        .expect("create visited staging source");
    let staging = gpu
        .create_buffer(&ApiBufferDescriptor {
            label: Some("visited staging"),
            size: 16,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        })
        .expect("create visited staging buffer");
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("visited staging copy"),
    });
    encoder.copy_buffer_to_buffer(&source, 0, &staging, 0, 16);
    let submission = gpu.submit(encoder.finish()).expect("submit visited copy");

    let mut visits = Vec::new();
    pollster::block_on(gpu.map_buffer(&staging, 8..16, Some(submission), |bytes| {
        visits.push(bytes.to_vec())
    }))
    .expect("map visited staging buffer");
    assert_eq!(visits.len(), 1);
    assert_eq!(bytemuck::cast_slice::<u8, u32>(&visits[0]), &expected[2..]);
}

#[test]
fn mapping_a_buffer_the_host_cannot_map_is_refused() {
    let Some(gpu) = try_init_gpu() else { return };
    let source = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("unmappable source"),
            contents: &[0; 16],
            usage: BufferUsages::COPY_SRC,
        })
        .expect("create unmappable source");

    let mut visited = false;
    let result = pollster::block_on(gpu.map_buffer(&source, 0..16, None, |_| visited = true));
    assert!(matches!(result, Err(GpuError::Command(_))), "{result:?}");
    assert!(!visited);
}

#[test]
fn mapped_staging_buffer_uses_the_latest_submission_when_unspecified() {
    let Some(gpu) = try_init_gpu() else { return };
    let expected = [9_u32, 10, 11, 12];
    let source = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("latest-submission readback source"),
            contents: bytemuck::cast_slice(&expected),
            usage: BufferUsages::COPY_SRC,
        })
        .expect("create latest-submission readback source");
    let staging = gpu
        .create_buffer_with_memory(
            &ApiBufferDescriptor {
                label: Some("latest-submission readback staging"),
                size: 16,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            },
            Some(MemoryIntent::CpuReadback),
        )
        .expect("create latest-submission readback staging");
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("latest-submission readback copy"),
    });
    encoder.copy_buffer_to_buffer(&source, 0, &staging, 0, 16);
    gpu.submit(encoder.finish())
        .expect("submit latest-submission readback copy");

    let bytes = pollster::block_on(gpu.read_buffer(&staging, 0..16, None))
        .expect("read staging buffer after latest submission");
    assert_eq!(bytemuck::cast_slice::<u8, u32>(&bytes), expected);
}

#[test]
fn stale_handle_returns_invalid_handle_error() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let handle = buffers.create(
        &gpu,
        &BufferDescriptor {
            label: "ephemeral",
            size: 64,
            usage: BufferUsages::STORAGE,
        },
    );
    buffers.destroy(handle).unwrap();

    assert!(matches!(
        buffers.get(handle),
        Err(GpuError::InvalidHandle { kind: "buffer", .. })
    ));
}

#[test]
fn texture_pool_reuses_released_textures() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();
    let descriptor = texture_descriptor(
        "pool test",
        64,
        64,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
    );

    let first = (0..100)
        .map(|_| pool.acquire(&mut textures, &gpu, &descriptor))
        .collect::<Vec<_>>();
    for handle in &first {
        pool.release(*handle);
    }
    let second = (0..100)
        .map(|_| pool.acquire(&mut textures, &gpu, &descriptor))
        .collect::<Vec<_>>();

    let first = first.into_iter().collect::<HashSet<_>>();
    let second = second.into_iter().collect::<HashSet<_>>();
    assert_eq!(first, second);
    assert_eq!(pool.available_count(), 0);
    assert_eq!(pool.in_use_count(), 100);
}

#[test]
fn offscreen_clear_roundtrips_through_acacia_commands() {
    let Some(gpu) = try_init_gpu() else { return };
    const WIDTH: u32 = 70;
    const HEIGHT: u32 = 3;
    let mut textures = TextureStore::new();
    let handle = textures.create(
        &gpu,
        &texture_descriptor(
            "clear target",
            WIDTH,
            HEIGHT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        ),
    );
    let attachments = [Some(RenderPassColorAttachment {
        view: textures.view(handle).unwrap(),
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load: LoadOp::Clear(Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            }),
            store: StoreOp::Store,
        },
    })];
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("phase gate clear"),
    });
    {
        let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("phase gate clear"),
            color_attachments: &attachments,
            ..Default::default()
        });
    }
    gpu.submit(encoder.finish()).expect("submit clear pass");

    let pixels = pollster::block_on(read_texture_rgba8(
        &gpu,
        textures.texture(handle).unwrap(),
        WIDTH,
        HEIGHT,
    ));
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == [255, 0, 0, 255])
    );
}

#[test]
fn texture_recreate_and_adapter_snapshot_use_backend_neutral_data() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
    let small = textures.create(&gpu, &texture_descriptor("small", 64, 64, usage));
    textures.destroy(small).unwrap();
    assert!(textures.view(small).is_err());

    let large = textures.create(&gpu, &texture_descriptor("large", 128, 128, usage));
    let texture = textures.texture(large).unwrap();
    assert_eq!((texture.width(), texture.height()), (128, 128));
    assert!(!gpu.adapter_info().name.is_empty());
    assert_eq!(gpu.adapter_info().backend, gpu.backend().id);
}
