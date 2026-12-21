use std::sync::Mutex;
use std::time::{Duration, Instant};

use acacia_compute_ffi::{
    acacia_compute_buffer_create, acacia_compute_buffer_set_data, acacia_readback_get_data, acacia_readback_poll,
    acacia_readback_release, acacia_readback_request_buffer, acacia_readback_request_texture,
};
use acacia_ecs::World;
use acacia_ffi_abi::{Out, out_value};
use acacia_gpu::compute_buffer::ComputeBufferRegistry;
use acacia_gpu::compute_shader::ComputeShaderRegistry;
use acacia_gpu::readback::ReadbackRegistry;
use acacia_gpu::{BufferStore, GpuDevice, ReadbackStatus, RenderTextureRegistry, TextureFormat, TextureStore};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

fn compute_world() -> World {
    let mut world = World::new();
    world.insert_resource(ComputeShaderRegistry::new());
    world.insert_resource(ComputeBufferRegistry::new());
    world.insert_resource(ReadbackRegistry::new());
    world
}

fn create_compute_buffer(count: i32) -> u64 {
    let (status, handle) = out_value(|out| acacia_compute_buffer_create(count, 1, 2, out));
    assert_eq!(status, StatusCode::Ok);
    handle
}

fn set_compute_data(handle: u64, data: &[u8]) -> StatusCode {
    // SAFETY: `data` is `data.len()` readable bytes.
    unsafe { acacia_compute_buffer_set_data(handle, data.as_ptr(), data.len() as i32) }
}

#[test]
fn compute_readback_roundtrips_an_unaligned_buffer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut world = compute_world();
    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            let buffer_handle = create_compute_buffer(3);
            let source = [4_u8, 5, 6];
            assert_eq!(set_compute_data(buffer_handle, &source), StatusCode::Ok);

            let mut readback_handle = 0_u64;
            let status = acacia_readback_request_buffer(buffer_handle, Out::from(&mut readback_handle));
            assert_eq!(status, StatusCode::Ok);
            scope.with_mut(|world| assert!(world.get_resource::<GpuDevice>().is_some()));
            scope.with_mut(|world| assert!(world.get_resource::<BufferStore>().is_some()));

            // Completion is signalled by the registry's readback worker thread,
            // so a fixed spin count can exhaust before that thread is scheduled
            // when the host is saturated. Wait on a generous wall-clock deadline
            // instead; the polls below still drive device progress each pass.
            let deadline = Instant::now() + Duration::from_secs(30);
            let readback_status = loop {
                scope.with_mut(|world| {
                    world
                        .resource::<GpuDevice>()
                        .poll_wait()
                        .expect("readback submission completes")
                });
                let mut polled = 0_u8;
                let status = acacia_readback_poll(readback_handle, Out::from(&mut polled));
                assert_eq!(status, StatusCode::Ok);
                scope.with_mut(|world| {
                    assert!(world.get_resource::<GpuDevice>().is_some());
                    assert!(world.get_resource::<BufferStore>().is_some());
                });
                if polled != ReadbackStatus::Pending as u8 || Instant::now() >= deadline {
                    break polled;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(readback_status, ReadbackStatus::Done as u8);

            let mut output = [0_u8; 3];
            // SAFETY: `output` is `output.len()` writable bytes.
            let status = unsafe { acacia_readback_get_data(readback_handle, output.as_mut_ptr(), output.len() as i32) };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(output, source);
            assert_eq!(acacia_readback_release(readback_handle), StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    let _ = world.remove_resource::<BufferStore>();
    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("readback GPU resources retire");
    }
}

#[test]
fn compute_readback_roundtrips_render_textures() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut world = compute_world();
    world.insert_resource(gpu);
    world.insert_resource(TextureStore::new());
    world.insert_resource(RenderTextureRegistry::new());

    let cases: [(TextureFormat, u32, u32); 2] = [
        (TextureFormat::Rgba8UnormSrgb, 3, 2),
        (TextureFormat::Rgba16Float, 3, 2),
    ];

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            for (format, width, height) in cases {
                let bpp = format.bytes_per_pixel();
                let expected: Vec<u8> = (0..(width as usize * height as usize * bpp))
                    .map(|i| (i as u8).wrapping_mul(13).wrapping_add(5))
                    .collect();

                let rt_handle = scope.with_mut(|world| {
                    let gpu = world.remove_resource::<GpuDevice>().unwrap();
                    let mut textures = world.remove_resource::<TextureStore>().unwrap();
                    let rt_h = world
                        .resource_mut::<RenderTextureRegistry>()
                        .create_with_gpu(width, height, format, &gpu, &mut textures)
                        .expect("render texture creates");
                    let color_id = {
                        let rt_reg = world.resource::<RenderTextureRegistry>();
                        let rt = rt_reg.get(rt_h).unwrap();
                        acacia_gpu::engine::RenderTextureState::of(rt).color_texture.unwrap()
                    };
                    let tex = textures.texture(color_id).unwrap();
                    gpu.write_texture(
                        acacia_gpu::api::TexelCopyTextureInfo {
                            texture: tex,
                            mip_level: 0,
                            origin: acacia_rhi::Origin3d::default(),
                            aspect: acacia_rhi::TextureAspect::All,
                        },
                        &expected,
                        acacia_rhi::BufferDataLayout {
                            offset: 0,
                            bytes_per_row: Some(width * bpp as u32),
                            rows_per_image: Some(height),
                        },
                        acacia_rhi::Extent3d {
                            width,
                            height,
                            depth_or_array_layers: 1,
                        },
                    )
                    .expect("texture upload succeeds");
                    world.insert_resource(textures);
                    world.insert_resource(gpu);
                    rt_h.value()
                });

                let mut readback_handle = 0_u64;
                let mut byte_length = 0_i32;
                let status = acacia_readback_request_texture(
                    rt_handle,
                    Out::from(&mut readback_handle),
                    Out::from(&mut byte_length),
                );
                assert_eq!(status, StatusCode::Ok);
                assert_ne!(readback_handle, 0);
                assert_eq!(byte_length, expected.len() as i32);

                let deadline = Instant::now() + Duration::from_secs(30);
                let readback_status = loop {
                    scope.with_mut(|world| {
                        world
                            .resource::<GpuDevice>()
                            .poll_wait()
                            .expect("texture readback submission completes")
                    });
                    let mut polled = 0_u8;
                    assert_eq!(
                        acacia_readback_poll(readback_handle, Out::from(&mut polled)),
                        StatusCode::Ok
                    );
                    if polled != ReadbackStatus::Pending as u8 || Instant::now() >= deadline {
                        break polled;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                };
                assert_eq!(readback_status, ReadbackStatus::Done as u8);

                let mut output = vec![0_u8; expected.len()];
                // SAFETY: `output` has `expected.len()` writable bytes.
                let status =
                    unsafe { acacia_readback_get_data(readback_handle, output.as_mut_ptr(), output.len() as i32) };
                assert_eq!(status, StatusCode::Ok);
                assert_eq!(output, expected);
                assert_eq!(acacia_readback_release(readback_handle), StatusCode::Ok);
            }
        })
        .expect("no world is bound");
    }

    let _ = world.remove_resource::<TextureStore>();
    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("texture readback GPU resources retire");
    }
}
