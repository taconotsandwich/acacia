use std::sync::Mutex;
use std::time::{Duration, Instant};

use acacia_ecs::World;
use acacia_gpu::compute_buffer::ComputeBufferRegistry;
use acacia_gpu::compute_shader::ComputeShaderRegistry;
use acacia_gpu::handle::Handle;
use acacia_gpu::readback::ReadbackRegistry;
use acacia_gpu::runtime_texture::{RuntimeTextureFormat, Tex2DRegistry};
use acacia_gpu::{
    BufferPool, BufferStore, GpuDevice, ReadbackStatus, TextureFormat, TexturePool, TextureStore,
};
use acacia_image::{ATEX_MAGIC, ATEX_V1, ImageFormat};
use acacia_render::{
    FrameTargetDescriptor, FrameTargetKind, RenderGraph, RenderPipeline, ScreenCaptureRequests,
    render_pipeline_system,
};
use acacia_rendering_ffi::screen_capture::{
    acacia_screen_capture_get_data, acacia_screen_capture_poll, acacia_screen_capture_release,
    acacia_screen_capture_request, acacia_screen_capture_size,
};
use acacia_rendering_ffi::texture::{acacia_texture2d_create_from_image, acacia_texture2d_destroy};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{Out, out_value};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_ffi::ffi::compute::{
    acacia_compute_buffer_create, acacia_compute_buffer_set_data, acacia_readback_get_data,
    acacia_readback_poll, acacia_readback_release, acacia_readback_request_buffer,
};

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

/// A 4x2 image whose top row is red and bottom row blue.
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn rows() -> Vec<u8> {
    [RED.repeat(4), BLUE.repeat(4)].concat()
}

/// An ATEX texture of `format`, `width` x `height`, with one level holding
/// `data`.
fn atex(format: ImageFormat, width: u32, height: u32, data: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(ATEX_MAGIC);
    bytes.extend_from_slice(&ATEX_V1.to_le_bytes());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&format.stable_id().to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(data);
    bytes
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
            let status =
                acacia_readback_request_buffer(buffer_handle, Out::from(&mut readback_handle));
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
            let status = unsafe {
                acacia_readback_get_data(readback_handle, output.as_mut_ptr(), output.len() as i32)
            };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(output, source);
            assert_eq!(acacia_readback_release(readback_handle), StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    let _ = world.remove_resource::<BufferStore>();
    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy()
            .expect("readback GPU resources retire");
    }
}

#[test]
fn rendered_frame_reads_back_through_screen_capture_calls() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (width, height) = (3, 2);
    let mut world = World::new();
    world.insert_resource(ScreenCaptureRequests::default());
    world.insert_resource(ReadbackRegistry::new());
    let mut textures = TextureStore::new();
    let target = FrameTargetDescriptor::new(
        FrameTargetKind::Test,
        "capture",
        width,
        height,
        TextureFormat::Rgba8Unorm,
    )
    .with_debug_readback()
    .create(&gpu, &mut textures);
    world.insert_resource(target);
    world.insert_resource(textures);
    world.insert_resource(BufferStore::new());
    world.insert_resource(BufferPool::new());
    world.insert_resource(TexturePool::new());
    world.insert_resource(RenderGraph::new(width, height));
    world.insert_resource(RenderPipeline::new());
    world.insert_resource(gpu);

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            let (status, handle) = out_value(|out| acacia_screen_capture_request(out));
            assert_eq!(status, StatusCode::Ok);
            assert_ne!(handle, 0);

            // The default output clears the frame to opaque black.
            scope.with_mut(render_pipeline_system);
            let (mut captured_width, mut captured_height) = (0, 0);
            assert_eq!(
                acacia_screen_capture_size(
                    handle,
                    Out::from(&mut captured_width),
                    Out::from(&mut captured_height),
                ),
                StatusCode::Ok
            );
            assert_eq!((captured_width, captured_height), (width, height));

            let deadline = Instant::now() + Duration::from_secs(20);
            let status = loop {
                let mut polled = 0_u8;
                assert_eq!(
                    acacia_screen_capture_poll(handle, Out::from(&mut polled)),
                    StatusCode::Ok
                );
                if polled != ReadbackStatus::Pending as u8 || Instant::now() >= deadline {
                    break polled;
                }
                std::thread::sleep(Duration::from_millis(1));
            };
            assert_eq!(status, ReadbackStatus::Done as u8);

            let mut pixels = vec![0xAA_u8; (width * height * 4) as usize];
            // SAFETY: `pixels` is `pixels.len()` writable bytes.
            let status = unsafe {
                acacia_screen_capture_get_data(handle, pixels.as_mut_ptr(), pixels.len() as i32)
            };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(pixels, [0, 0, 0, 255].repeat((width * height) as usize));
            assert_eq!(acacia_screen_capture_release(handle), StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy()
            .expect("screen capture GPU resources retire");
    }
}

#[test]
fn image_texture_uploads_at_once_and_refuses_an_oversized_image() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let max = gpu.limits().max_texture_dimension_2d;
    let mut world = World::new();
    world.insert_resource(Tex2DRegistry::new());
    world.insert_resource(TextureStore::new());
    world.insert_resource(gpu);

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            let bytes = atex(ImageFormat::Rgba8, 4, 2, &rows());
            let (status, handle) = out_value(|out| {
                // SAFETY: `bytes` is `bytes.len()` readable bytes.
                unsafe {
                    acacia_texture2d_create_from_image(bytes.as_ptr(), bytes.len() as i32, 1, out)
                }
            });
            assert_eq!(status, StatusCode::Ok);
            scope.with_mut(|world| {
                let registry = world.resource::<Tex2DRegistry>();
                let texture = registry
                    .get(Handle::from_bits(handle))
                    .expect("the handle names the new texture");
                assert_eq!(texture.format, RuntimeTextureFormat::RGBA8Srgb);
                assert_eq!(texture.cpu_buffer, rows());
                assert!(
                    texture.gpu_texture.is_some(),
                    "the texture is drawable at once"
                );
                assert!(!texture.gpu_dirty);
            });

            let wide = atex(
                ImageFormat::Rgba8,
                max + 1,
                1,
                &vec![0; (max as usize + 1) * 4],
            );
            let (status, _) = out_value(|out| {
                // SAFETY: `wide` is `wide.len()` readable bytes.
                unsafe {
                    acacia_texture2d_create_from_image(wide.as_ptr(), wide.len() as i32, 1, out)
                }
            });
            assert_eq!(status, StatusCode::InvalidArgument);
            let message = peek_last_error();
            assert!(message.contains(&format!("{}x1", max + 1)), "{message}");
            assert!(message.contains(&format!("at most {max}")), "{message}");

            assert_eq!(acacia_texture2d_destroy(handle), StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy()
            .expect("texture GPU resources retire");
    }
}
