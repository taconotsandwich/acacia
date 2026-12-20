use std::sync::Mutex;
use std::time::{Duration, Instant};

use acacia_ecs::World;
use acacia_ffi_abi::{Out, out_value};
use acacia_gpu::readback::ReadbackRegistry;
use acacia_gpu::runtime_texture::RuntimeTextureRegistry;
use acacia_gpu::{
    BufferPool, BufferStore, GpuDevice, ReadbackStatus, TextureFormat as GpuTextureFormat, TexturePool, TextureStore,
};
use acacia_image::{ATEX_MAGIC, ATEX_VERSION, ImageFormat};
use acacia_render::{
    AcaciaRenderer, FrameTargetDescriptor, FrameTargetKind, RenderGraph, ScreenCaptureRequests, render_pipeline_system,
};
use acacia_rendering_ffi::screen_capture::{
    acacia_screen_capture_get_data, acacia_screen_capture_poll, acacia_screen_capture_release,
    acacia_screen_capture_request, acacia_screen_capture_size,
};
use acacia_rendering_ffi::texture::{acacia_runtime_texture_create_from_image, acacia_runtime_texture_destroy};
use acacia_rhi::Handle;
use acacia_rhi::TextureFormat;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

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
    bytes.extend_from_slice(&ATEX_VERSION.to_le_bytes());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&format.stable_id().to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(data);
    bytes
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
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(acacia_render::config::RenderFeatureConstructorRegistry::new());
    let empty_config = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(acacia_binary::Table::new()))
        .expect("empty config encodes");
    acacia_render::config::apply_authored_config(&mut world, &empty_config).expect("empty renderer assembles");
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
                acacia_screen_capture_size(handle, Out::from(&mut captured_width), Out::from(&mut captured_height),),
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
            let status = unsafe { acacia_screen_capture_get_data(handle, pixels.as_mut_ptr(), pixels.len() as i32) };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(pixels, [0, 0, 0, 255].repeat((width * height) as usize));
            assert_eq!(acacia_screen_capture_release(handle), StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("screen capture GPU resources retire");
    }
}

#[test]
fn image_texture_uploads_at_once_and_refuses_an_oversized_image() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let max = gpu.limits().max_texture_dimension_2d;
    let mut world = World::new();
    world.insert_resource(RuntimeTextureRegistry::new());
    world.insert_resource(TextureStore::new());
    world.insert_resource(gpu);

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            let bytes = atex(ImageFormat::Rgba8, 4, 2, &rows());
            let (status, handle) = out_value(|out| {
                // SAFETY: `bytes` is `bytes.len()` readable bytes.
                unsafe { acacia_runtime_texture_create_from_image(bytes.as_ptr(), bytes.len() as i32, 1, out) }
            });
            assert_eq!(status, StatusCode::Ok);
            scope.with_mut(|world| {
                let registry = world.resource::<RuntimeTextureRegistry>();
                let texture = registry
                    .get(Handle::from_bits(handle).unwrap())
                    .expect("the handle names the new texture");
                assert_eq!(texture.format, GpuTextureFormat::Rgba8UnormSrgb);
                assert_eq!(texture.cpu_buffer, rows());
                assert!(texture.gpu_texture.is_some(), "the texture is drawable at once");
                assert!(!texture.gpu_dirty);
            });

            let wide = atex(ImageFormat::Rgba8, max + 1, 1, &vec![0; (max as usize + 1) * 4]);
            let (status, _) = out_value(|out| {
                // SAFETY: `wide` is `wide.len()` readable bytes.
                unsafe { acacia_runtime_texture_create_from_image(wide.as_ptr(), wide.len() as i32, 1, out) }
            });
            assert_eq!(status, StatusCode::InvalidArgument);
            let message = peek_last_error();
            assert!(message.contains(&format!("{}x1", max + 1)), "{message}");
            assert!(message.contains(&format!("at most {max}")), "{message}");

            assert_eq!(acacia_runtime_texture_destroy(handle), StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("texture GPU resources retire");
    }
}
