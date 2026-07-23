use std::collections::HashSet;
use std::sync::OnceLock;

use acacia_gpu::api::{
    BufferDescriptor as ApiBufferDescriptor, BufferInitDescriptor, CommandEncoderDescriptor,
    RenderPassColorAttachment, RenderPassDescriptor,
};
use acacia_gpu::{
    read_texture_rgba8, BufferDescriptor, BufferStore, BufferUsages, Color, Extent3d, GpuDevice,
    GpuError, LoadOp, MemoryIntent, Operations, StoreOp, TextureDescriptor, TextureDimension,
    TextureFormat, TexturePool, TextureStore, TextureUsages,
};

fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(device)) = GPU.get() {
                    let _ = device.poll_and_destroy();
                }
                unsafe { _exit(0) }
            }
            unsafe {
                let _ = atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(GpuError::NoAdapter(failure)) => {
            eprintln!("skipping GPU test: {failure}");
            None
        }
        Err(error) => panic!("initialize GPU test device: {error}"),
    })
    .as_ref()
}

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
    match GpuDevice::new(None) {
        Ok(device) => assert!(!device.is_device_lost()),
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
                mapped_at_creation: false,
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
                mapped_at_creation: false,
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
        gpu,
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
        .map(|_| pool.acquire(&mut textures, gpu, &descriptor))
        .collect::<Vec<_>>();
    for handle in &first {
        pool.release(*handle);
    }
    let second = (0..100)
        .map(|_| pool.acquire(&mut textures, gpu, &descriptor))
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
        gpu,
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

    let pixels = read_texture_rgba8(gpu, textures.texture(handle).unwrap(), WIDTH, HEIGHT);
    assert!(pixels
        .chunks_exact(4)
        .all(|pixel| pixel == [255, 0, 0, 255]));
}

#[test]
fn texture_recreate_and_adapter_snapshot_use_backend_neutral_data() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
    let small = textures.create(gpu, &texture_descriptor("small", 64, 64, usage));
    textures.destroy(small).unwrap();
    assert!(textures.view(small).is_err());

    let large = textures.create(gpu, &texture_descriptor("large", 128, 128, usage));
    let texture = textures.texture(large).unwrap();
    assert_eq!((texture.width(), texture.height()), (128, 128));
    assert!(!gpu.adapter_info().name.is_empty());
    assert_eq!(gpu.adapter_info().backend, gpu.backend().id);
}
