use acacia_ecs::World;
use acacia_ffi_abi::out_value;
use acacia_gpu::engine::readback_error_code;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Mutex;

use super::*;
use crate::readback_error::{NO_ERROR, acacia_readback_last_error};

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

/// The status byte of a capture and the error byte beside it.
fn poll(handle: u64) -> (u8, u8) {
    let (mut polled, mut error) = (0, 0);
    assert_eq!(
        acacia_screen_capture_poll(handle, Out::from(&mut polled), Out::from(&mut error)),
        StatusCode::Ok
    );
    (polled, error)
}

fn last_error() -> u8 {
    acacia_readback_last_error()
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

        assert_eq!(poll(handle), (0, NO_ERROR));
        assert_eq!(last_error(), NO_ERROR);
        assert_eq!(size(handle), (StatusCode::NotReady, 0, 0));
        assert_eq!(peek_last_error(), ReadbackError::NotReady.to_string());
        assert_eq!(last_error(), readback_error_code(ReadbackError::NotReady));
        let mut output = [0_u8; 4];
        // SAFETY: `output` is 4 writable bytes.
        let status = unsafe { acacia_screen_capture_get_data(handle, output.as_mut_ptr(), 4) };
        assert_eq!(status, StatusCode::NotReady);
        assert_eq!(peek_last_error(), ReadbackError::NotReady.to_string());

        assert_eq!(acacia_screen_capture_release(handle), StatusCode::Ok);
        assert_eq!(last_error(), NO_ERROR);
        assert_eq!(acacia_screen_capture_release(handle), StatusCode::InvalidArgument);
        assert_eq!(last_error(), readback_error_code(ReadbackError::AlreadyReleased));
    })
    .expect("no world is bound");
}

#[test]
fn a_failed_capture_says_why() {
    let mut world = capture_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |scope| {
        let handle = request();
        scope.with_mut(|world| {
            assert!(
                world
                    .resource_mut::<ReadbackRegistry>()
                    .fail(readback_handle(handle), ReadbackError::ScreenNotCopyable)
            );
        });
        let code = readback_error_code(ReadbackError::ScreenNotCopyable);
        assert_eq!(poll(handle), (2, code));
        assert_eq!(size(handle).0, StatusCode::InvalidArgument);
        assert_eq!(last_error(), code);
        let mut output = [0_u8; 4];
        // SAFETY: `output` is 4 writable bytes.
        let status = unsafe { acacia_screen_capture_get_data(handle, output.as_mut_ptr(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(last_error(), code);
    })
    .expect("no world is bound");
}

#[test]
fn screen_capture_rejects_null_outputs_and_invalid_handles() {
    let mut world = capture_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_screen_capture_request(Out::null()), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_handle: null pointer");
        let mut byte = 0;
        assert_eq!(
            acacia_screen_capture_poll(123, Out::null(), Out::from(&mut byte)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_status: null pointer");
        assert_eq!(
            acacia_screen_capture_poll(123, Out::from(&mut byte), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_error: null pointer");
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

        let mut error = 0;
        let status = acacia_screen_capture_poll(123, Out::from(&mut byte), Out::from(&mut error));
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), ReadbackError::AlreadyReleased.to_string());
        assert_eq!(size(123).0, StatusCode::InvalidArgument);
        let mut output = [0_u8; 4];
        // SAFETY: `output` is 4 writable bytes.
        let status = unsafe { acacia_screen_capture_get_data(123, output.as_mut_ptr(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_screen_capture_release(123), StatusCode::InvalidArgument);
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
        assert_eq!(peek_last_error(), ReadbackError::ReadbackUnavailable.to_string());
        assert_eq!(last_error(), readback_error_code(ReadbackError::ReadbackUnavailable));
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
fn off_thread_screen_capture_release_queues_for_drain_and_survives_world_drop() {
    let mut world_a = capture_world();
    let mut world_b = capture_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();

    let handle_a = enter_world(&mut world_a, |_| request()).expect("no world is bound");
    let handle_b = enter_world(&mut world_b, |_| request()).expect("no world is bound");

    let (status_a, status_bogus) = std::thread::spawn(move || {
        (
            acacia_screen_capture_release(handle_a),
            acacia_screen_capture_release(1 << 32),
        )
    })
    .join()
    .unwrap();
    assert_eq!(status_a, StatusCode::Ok);
    assert_eq!(status_bogus, StatusCode::InternalError);

    assert_eq!(world_b.resource_mut::<ReadbackRegistry>().drain_dropped(), 0);
    assert!(
        world_b
            .resource::<ReadbackRegistry>()
            .status(ReadbackHandle::from_bits(handle_b).unwrap())
            .is_some()
    );

    assert_eq!(world_a.resource_mut::<ReadbackRegistry>().drain_dropped(), 1);
    assert!(
        world_a
            .resource::<ReadbackRegistry>()
            .status(ReadbackHandle::from_bits(handle_a).unwrap())
            .is_none()
    );

    drop(world_b);
    let late = std::thread::spawn(move || acacia_screen_capture_release(handle_b))
        .join()
        .unwrap();
    assert_eq!(late, StatusCode::Ok);
}
