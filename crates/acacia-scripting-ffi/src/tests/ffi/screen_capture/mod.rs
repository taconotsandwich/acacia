use std::sync::Mutex;
use std::time::{Duration, Instant};

use acacia_gpu::{
    BufferPool, BufferStore, ReadbackStatus, TextureFormat, TexturePool, TextureStore,
};
use acacia_render::{
    FrameTargetDescriptor, FrameTargetKind, RenderGraph, RenderPipeline, render_pipeline_system,
};
use acacia_scripting_core::abi::out_value;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

fn capture_world() -> World {
    let mut world = World::new();
    world.insert_resource(ScreenCaptureRequests::default());
    world.insert_resource(ReadbackRegistry::new());
    world
}

fn request() -> u64 {
    let (status, handle) = out_value(|out| acacia_screen_capture_request(out));
    assert_eq!(status, StatusCode::Ok);
    assert_ne!(handle, 0);
    handle
}

fn poll(handle: u64) -> u8 {
    let (status, polled) = out_value(|out| acacia_screen_capture_poll(handle, out));
    assert_eq!(status, StatusCode::Ok);
    polled
}

fn size(handle: u64) -> (StatusCode, u32, u32) {
    let (mut width, mut height) = (0, 0);
    let status = acacia_screen_capture_size(handle, Out::from(&mut width), Out::from(&mut height));
    (status, width, height)
}

#[test]
fn a_request_waits_for_a_frame_without_a_size_or_pixels() {
    let mut world = capture_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |scope| {
        let handle = request();
        scope.with_mut(|world| assert!(world.resource::<ScreenCaptureRequests>().is_waiting()));

        assert_eq!(poll(handle), ReadbackStatus::Pending as u8);
        assert_eq!(size(handle), (StatusCode::NotReady, 0, 0));
        assert_eq!(
            peek_last_error(),
            "no frame has taken the screen capture yet"
        );
        let mut output = [0_u8; 4];
        // SAFETY: `output` is 4 writable bytes.
        let status = unsafe { acacia_screen_capture_get_data(handle, output.as_mut_ptr(), 4) };
        assert_eq!(status, StatusCode::NotReady);
        assert_eq!(peek_last_error(), "the screen capture is not done");

        assert_eq!(acacia_screen_capture_release(handle), StatusCode::Ok);
        assert_eq!(
            acacia_screen_capture_release(handle),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn screen_capture_rejects_null_outputs_and_invalid_handles() {
    let mut world = capture_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_screen_capture_request(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_handle: null pointer");
        assert_eq!(
            acacia_screen_capture_poll(123, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_status: null pointer");
        let mut height = 0;
        assert_eq!(
            acacia_screen_capture_size(123, Out::null(), Out::from(&mut height)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_width: null pointer");
        let mut width = 0;
        assert_eq!(
            acacia_screen_capture_size(123, Out::from(&mut width), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_height: null pointer");
        // SAFETY: a null buffer with a length is rejected before anything is written.
        let status = unsafe { acacia_screen_capture_get_data(123, std::ptr::null_mut(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_ptr: null pointer with length 4");

        let (status, _) = out_value(|out| acacia_screen_capture_poll(123, out));
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "invalid screen capture handle");
        assert_eq!(size(123).0, StatusCode::InvalidArgument);
        let mut output = [0_u8; 4];
        // SAFETY: `output` is 4 writable bytes.
        let status = unsafe { acacia_screen_capture_get_data(123, output.as_mut_ptr(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            acacia_screen_capture_release(123),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn screen_capture_needs_the_render_core_resources() {
    let mut world = World::new();
    world.insert_resource(ReadbackRegistry::new());
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |scope| {
        let (status, handle) = out_value(|out| acacia_screen_capture_request(out));
        assert_eq!(status, StatusCode::InternalError);
        assert_eq!(handle, 0);
        assert_eq!(
            peek_last_error(),
            "screen capture requires the ScreenCaptureRequests and ReadbackRegistry resources"
        );
        scope.with_mut(|world| assert!(world.get_resource::<ReadbackRegistry>().is_some()));
    })
    .expect("no world is bound");

    let mut world = World::new();
    world.insert_resource(ScreenCaptureRequests::default());
    enter_world(&mut world, |_| {
        let (status, _) = out_value(|out| acacia_screen_capture_request(out));
        assert_eq!(status, StatusCode::InternalError);
        assert_eq!(size(1).0, StatusCode::InternalError);
    })
    .expect("no world is bound");
}

#[test]
fn a_rendered_frame_reads_back_through_the_screen_capture_calls() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (width, height) = (3, 2);
    let mut world = capture_world();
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
            let handle = request();
            // The default output clears the frame to opaque black.
            scope.with_mut(render_pipeline_system);
            assert_eq!(size(handle), (StatusCode::Ok, width, height));

            let deadline = Instant::now() + Duration::from_secs(20);
            let status = loop {
                let status = poll(handle);
                if status != ReadbackStatus::Pending as u8 || Instant::now() >= deadline {
                    break status;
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
