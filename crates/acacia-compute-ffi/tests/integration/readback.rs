use std::sync::Mutex;
use std::time::{Duration, Instant};

use acacia_compute_ffi::{
    acacia_compute_buffer_create, acacia_compute_buffer_destroy, acacia_compute_buffer_set_data,
    acacia_readback_get_data, acacia_readback_poll, acacia_readback_release, acacia_readback_request_buffer,
    acacia_readback_request_texture,
};
use acacia_ecs::World;
use acacia_ffi_abi::{Out, out_value};
use acacia_gpu::compute_buffer::ComputeBufferRegistry;
use acacia_gpu::compute_shader::ComputeShaderRegistry;
use acacia_gpu::readback::{
    BufferReadbackQueue, ReadbackRegistry, TextureReadbackQueue, execute_buffer_readbacks, execute_texture_readbacks,
};
use acacia_gpu::{BufferStore, GpuDevice, RuntimeRenderTextureRegistry, TextureFormat, TextureStore};
use acacia_rendering_ffi::texture::acacia_runtime_render_texture_destroy;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

/// What a poll writes for a request that waits and for one that is finished.
const PENDING: u8 = 0;
const DONE: u8 = 1;

fn compute_world() -> World {
    let mut world = World::new();
    world.insert_resource(ComputeShaderRegistry::new());
    world.insert_resource(ComputeBufferRegistry::new());
    world.insert_resource(ReadbackRegistry::new());
    world.insert_resource(BufferReadbackQueue::new());
    world.insert_resource(TextureReadbackQueue::new());
    world
}

fn flush_buffer_readbacks(world: &mut World) {
    let gpu = world.resource::<GpuDevice>().clone();
    let mut queue = world.remove_resource::<BufferReadbackQueue>().unwrap();
    let mut compute_buffers = world.remove_resource::<ComputeBufferRegistry>().unwrap();
    let mut readbacks = world.remove_resource::<ReadbackRegistry>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    execute_buffer_readbacks(
        &mut queue,
        &mut compute_buffers,
        Some(&mut readbacks),
        &gpu,
        &mut buffers,
    );
    world.insert_resource(buffers);
    world.insert_resource(readbacks);
    world.insert_resource(compute_buffers);
    world.insert_resource(queue);
}

fn flush_texture_readbacks(world: &mut World) {
    let gpu = world.resource::<GpuDevice>().clone();
    let mut queue = world.remove_resource::<TextureReadbackQueue>().unwrap();
    let mut runtime_render_textures = world.remove_resource::<RuntimeRenderTextureRegistry>().unwrap();
    let mut readbacks = world.remove_resource::<ReadbackRegistry>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    execute_texture_readbacks(
        &mut queue,
        &mut runtime_render_textures,
        Some(&mut readbacks),
        &gpu,
        &mut textures,
    );
    world.insert_resource(textures);
    world.insert_resource(readbacks);
    world.insert_resource(runtime_render_textures);
    world.insert_resource(queue);
}

fn create_compute_buffer(count: i32) -> u64 {
    let (status, handle) = out_value(|out| acacia_compute_buffer_create(count, 1, out));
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
            scope.with_mut(|world| {
                assert!(world.get_resource::<GpuDevice>().is_some());
                assert!(world.get_resource::<BufferStore>().is_some());
                assert_eq!(world.resource::<BufferReadbackQueue>().len(), 1);
            });
            let mut polled_before_flush = 0_u8;
            assert_eq!(
                acacia_readback_poll(readback_handle, Out::from(&mut polled_before_flush), Out::from(&mut 0)),
                StatusCode::Ok
            );
            assert_eq!(polled_before_flush, PENDING);
            scope.with_mut(flush_buffer_readbacks);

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
                let status = acacia_readback_poll(readback_handle, Out::from(&mut polled), Out::from(&mut 0));
                assert_eq!(status, StatusCode::Ok);
                scope.with_mut(|world| {
                    assert!(world.get_resource::<GpuDevice>().is_some());
                    assert!(world.get_resource::<BufferStore>().is_some());
                });
                if polled != PENDING || Instant::now() >= deadline {
                    break polled;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(readback_status, DONE);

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
    world.insert_resource(RuntimeRenderTextureRegistry::new());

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
                        .resource_mut::<RuntimeRenderTextureRegistry>()
                        .create_with_gpu(width, height, format, &gpu, &mut textures)
                        .expect("render texture creates");
                    let color_id = {
                        let rt_reg = world.resource::<RuntimeRenderTextureRegistry>();
                        let rt = rt_reg.get(rt_h).unwrap();
                        acacia_gpu::engine::RuntimeRenderTextureState::of(rt)
                            .color_texture
                            .unwrap()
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
                let mut polled_before_flush = 0_u8;
                assert_eq!(
                    acacia_readback_poll(readback_handle, Out::from(&mut polled_before_flush), Out::from(&mut 0)),
                    StatusCode::Ok
                );
                assert_eq!(polled_before_flush, PENDING);
                scope.with_mut(flush_texture_readbacks);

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
                        acacia_readback_poll(readback_handle, Out::from(&mut polled), Out::from(&mut 0)),
                        StatusCode::Ok
                    );
                    if polled != PENDING || Instant::now() >= deadline {
                        break polled;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                };
                assert_eq!(readback_status, DONE);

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

#[test]
fn readback_request_texture_reads_pixels_written_later_in_the_same_frame() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut world = compute_world();
    world.insert_resource(gpu);
    world.insert_resource(TextureStore::new());
    world.insert_resource(RuntimeRenderTextureRegistry::new());

    let width = 2_u32;
    let height = 2_u32;
    let format = TextureFormat::Rgba8UnormSrgb;
    let before_pixels = [10_u8, 20, 30, 255].repeat((width * height) as usize);
    let rendered_pixels = [200_u8, 150, 75, 255].repeat((width * height) as usize);

    let (rt_handle, color_id) = {
        let gpu = world.remove_resource::<GpuDevice>().unwrap();
        let mut textures = world.remove_resource::<TextureStore>().unwrap();
        let rt_h = world
            .resource_mut::<RuntimeRenderTextureRegistry>()
            .create_with_gpu(width, height, format, &gpu, &mut textures)
            .expect("render texture creates");
        let color_id = acacia_gpu::engine::RuntimeRenderTextureState::of(
            world.resource::<RuntimeRenderTextureRegistry>().get(rt_h).unwrap(),
        )
        .color_texture
        .unwrap();
        let tex = textures.texture(color_id).unwrap();
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            &before_pixels,
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            acacia_rhi::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
        world.insert_resource(textures);
        world.insert_resource(gpu);
        (rt_h.value(), color_id)
    };

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            let mut readback_handle = 0_u64;
            let mut byte_length = 0_i32;
            assert_eq!(
                acacia_readback_request_texture(
                    rt_handle,
                    Out::from(&mut readback_handle),
                    Out::from(&mut byte_length),
                ),
                StatusCode::Ok
            );

            // Simulate Phase::Render drawing the current frame's pixels after Update requested the readback.
            scope.with_mut(|world| {
                {
                    let gpu = world.resource::<GpuDevice>();
                    let textures = world.resource::<TextureStore>();
                    let tex = textures.texture(color_id).unwrap();
                    gpu.write_texture(
                        acacia_gpu::api::TexelCopyTextureInfo {
                            texture: tex,
                            mip_level: 0,
                            origin: acacia_rhi::Origin3d::default(),
                            aspect: acacia_rhi::TextureAspect::All,
                        },
                        &rendered_pixels,
                        acacia_rhi::BufferDataLayout {
                            offset: 0,
                            bytes_per_row: Some(width * 4),
                            rows_per_image: Some(height),
                        },
                        acacia_rhi::Extent3d {
                            width,
                            height,
                            depth_or_array_layers: 1,
                        },
                    )
                    .unwrap();
                }
                flush_texture_readbacks(world);
            });

            let deadline = Instant::now() + Duration::from_secs(30);
            let readback_status = loop {
                scope.with_mut(|world| world.resource::<GpuDevice>().poll_wait().unwrap());
                let mut polled = 0_u8;
                assert_eq!(
                    acacia_readback_poll(readback_handle, Out::from(&mut polled), Out::from(&mut 0)),
                    StatusCode::Ok
                );
                if polled != PENDING || Instant::now() >= deadline {
                    break polled;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(readback_status, DONE);

            let mut output = vec![0_u8; rendered_pixels.len()];
            // SAFETY: `output` has `rendered_pixels.len()` writable bytes.
            let status = unsafe { acacia_readback_get_data(readback_handle, output.as_mut_ptr(), output.len() as i32) };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(
                output, rendered_pixels,
                "C# texture readback must read the current frame's rendered pixels, not the prior frame"
            );
            assert_eq!(acacia_readback_release(readback_handle), StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    let _ = world.remove_resource::<TextureStore>();
    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("texture readback GPU resources retire");
    }
}

#[test]
fn readback_request_buffer_reads_bytes_written_later_in_the_same_frame() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut world = compute_world();
    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());

    let before_bytes = [1_u8, 2, 3, 4];
    let dispatched_bytes = [101_u8, 102, 103, 104];

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            let buffer_handle = create_compute_buffer(4);
            assert_eq!(set_compute_data(buffer_handle, &before_bytes), StatusCode::Ok);

            let mut readback_handle = 0_u64;
            assert_eq!(
                acacia_readback_request_buffer(buffer_handle, Out::from(&mut readback_handle)),
                StatusCode::Ok
            );

            // Simulate ComputeDispatch running in PreRender after Update requested the readback.
            scope.with_mut(|world| {
                let gpu = world.resource::<GpuDevice>().clone();
                let mut buffers = world.remove_resource::<BufferStore>().unwrap();
                let buf_h = acacia_rhi::Handle::from_bits(buffer_handle).unwrap();
                let gpu_buf = world
                    .resource_mut::<ComputeBufferRegistry>()
                    .ensure_gpu_buffer(buf_h, &gpu, &mut buffers)
                    .unwrap();
                buffers.write(&gpu, gpu_buf, 0, &dispatched_bytes).unwrap();
                world.insert_resource(buffers);
                flush_buffer_readbacks(world);
            });

            let deadline = Instant::now() + Duration::from_secs(30);
            let readback_status = loop {
                scope.with_mut(|world| world.resource::<GpuDevice>().poll_wait().unwrap());
                let mut polled = 0_u8;
                assert_eq!(
                    acacia_readback_poll(readback_handle, Out::from(&mut polled), Out::from(&mut 0)),
                    StatusCode::Ok
                );
                if polled != PENDING || Instant::now() >= deadline {
                    break polled;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(readback_status, DONE);

            let mut output = [0_u8; 4];
            // SAFETY: `output` has 4 writable bytes.
            let status = unsafe { acacia_readback_get_data(readback_handle, output.as_mut_ptr(), output.len() as i32) };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(
                output, dispatched_bytes,
                "C# buffer readback must read bytes written by a same-frame dispatch"
            );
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
fn destroy_right_after_readback_request_still_returns_buffer_and_texture_data() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut world = compute_world();
    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());
    world.insert_resource(TextureStore::new());
    world.insert_resource(RuntimeRenderTextureRegistry::new());

    let expected_buf = [11_u8, 22, 33, 44, 55];
    let width = 2_u32;
    let height = 2_u32;
    let expected_tex = [210_u8, 120, 45, 255].repeat((width * height) as usize);

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            let buffer_handle = create_compute_buffer(expected_buf.len() as i32);
            assert_eq!(set_compute_data(buffer_handle, &expected_buf), StatusCode::Ok);

            let rt_handle = scope.with_mut(|world| {
                let gpu = world.remove_resource::<GpuDevice>().unwrap();
                let mut textures = world.remove_resource::<TextureStore>().unwrap();
                let rt_h = world
                    .resource_mut::<RuntimeRenderTextureRegistry>()
                    .create_with_gpu(width, height, TextureFormat::Rgba8UnormSrgb, &gpu, &mut textures)
                    .unwrap();
                let color_id = acacia_gpu::engine::RuntimeRenderTextureState::of(
                    world.resource::<RuntimeRenderTextureRegistry>().get(rt_h).unwrap(),
                )
                .color_texture
                .unwrap();
                gpu.write_texture(
                    acacia_gpu::api::TexelCopyTextureInfo {
                        texture: textures.texture(color_id).unwrap(),
                        mip_level: 0,
                        origin: acacia_rhi::Origin3d::default(),
                        aspect: acacia_rhi::TextureAspect::All,
                    },
                    &expected_tex,
                    acacia_rhi::BufferDataLayout {
                        offset: 0,
                        bytes_per_row: Some(width * 4),
                        rows_per_image: Some(height),
                    },
                    acacia_rhi::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                )
                .unwrap();
                world.insert_resource(textures);
                world.insert_resource(gpu);
                rt_h.value()
            });

            // Request then immediately destroy both handles in the same frame (C# Dispose).
            let mut buf_rb = 0_u64;
            assert_eq!(
                acacia_readback_request_buffer(buffer_handle, Out::from(&mut buf_rb)),
                StatusCode::Ok
            );
            assert_eq!(acacia_compute_buffer_destroy(buffer_handle), StatusCode::Ok);

            let mut tex_rb = 0_u64;
            let mut tex_len = 0_i32;
            assert_eq!(
                acacia_readback_request_texture(rt_handle, Out::from(&mut tex_rb), Out::from(&mut tex_len)),
                StatusCode::Ok
            );
            assert_eq!(tex_len, expected_tex.len() as i32);
            assert_eq!(acacia_runtime_render_texture_destroy(rt_handle), StatusCode::Ok);

            // End-of-frame runs readbacks before release.
            scope.with_mut(|world| {
                flush_buffer_readbacks(world);
                acacia_gpu::plugin::drain_dropped_compute_objects_system(world);
                flush_texture_readbacks(world);
                acacia_gpu::plugin::drain_dropped_textures_system(world);
            });

            let mut wait = |handle: u64| {
                let deadline = Instant::now() + Duration::from_secs(30);
                loop {
                    scope.with_mut(|world| world.resource::<GpuDevice>().poll_wait().unwrap());
                    let mut polled = 0_u8;
                    assert_eq!(
                        acacia_readback_poll(handle, Out::from(&mut polled), Out::from(&mut 0)),
                        StatusCode::Ok
                    );
                    if polled != PENDING || Instant::now() >= deadline {
                        return polled;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            };
            assert_eq!(
                wait(buf_rb),
                DONE,
                "buffer readback must succeed when buffer is destroyed right after request"
            );
            assert_eq!(
                wait(tex_rb),
                DONE,
                "texture readback must succeed when render texture is destroyed right after request"
            );

            let mut buf_out = vec![0_u8; expected_buf.len()];
            // SAFETY: `buf_out` has `expected_buf.len()` writable bytes.
            let buf_status = unsafe { acacia_readback_get_data(buf_rb, buf_out.as_mut_ptr(), buf_out.len() as i32) };
            assert_eq!(buf_status, StatusCode::Ok);
            assert_eq!(buf_out, expected_buf);

            let mut tex_out = vec![0_u8; expected_tex.len()];
            // SAFETY: `tex_out` has `expected_tex.len()` writable bytes.
            let tex_status = unsafe { acacia_readback_get_data(tex_rb, tex_out.as_mut_ptr(), tex_out.len() as i32) };
            assert_eq!(tex_status, StatusCode::Ok);
            assert_eq!(tex_out, expected_tex);

            assert_eq!(acacia_readback_release(buf_rb), StatusCode::Ok);
            assert_eq!(acacia_readback_release(tex_rb), StatusCode::Ok);
            scope.with_mut(|world| {
                assert!(
                    world
                        .resource::<ComputeBufferRegistry>()
                        .get(acacia_rhi::Handle::from_bits(buffer_handle).unwrap())
                        .is_none(),
                    "ComputeRelease must destroy the deferred compute buffer"
                );
                assert!(
                    world
                        .resource::<RuntimeRenderTextureRegistry>()
                        .get(acacia_rhi::Handle::from_bits(rt_handle).unwrap())
                        .is_none(),
                    "TextureRelease must destroy the deferred render texture"
                );
            });
        })
        .expect("no world is bound");
    }

    let _ = world.remove_resource::<TextureStore>();
    let _ = world.remove_resource::<BufferStore>();
    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("readback GPU resources retire");
    }
}
