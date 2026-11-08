use std::mem::MaybeUninit;

use acacia_ecs::World;
use acacia_gpu::compute_buffer::ComputeBufferRegistry;
use acacia_gpu::compute_shader::ComputeShaderRegistry;
use acacia_gpu::readback::ReadbackRegistry;
use acacia_gpu::{BufferStore, GpuDevice, ReadbackStatus};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Mutex;

use super::*;

static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

fn setup_world() -> World {
    let mut world = World::new();
    world.insert_resource(ComputeShaderRegistry::new());
    world.insert_resource(ComputeBufferRegistry::new());
    world.insert_resource(ReadbackRegistry::new());
    world
}

/// Create a raw buffer of `count` bytes and return its handle.
fn create_buffer(count: i32) -> u64 {
    let mut handle = MaybeUninit::<u64>::uninit();
    let status = acacia_compute_buffer_create(count, 1, 2, Some(&mut handle));
    assert_eq!(status, StatusCode::Ok);
    // SAFETY: the export returned Ok, so it wrote the slot.
    unsafe { handle.assume_init() }
}

fn set_data(handle: u64, data: &[u8]) -> StatusCode {
    // SAFETY: `data` is `data.len()` readable bytes.
    unsafe { acacia_compute_buffer_set_data(handle, data.as_ptr(), data.len() as i32) }
}

#[test]
fn compute_shader_uniform_setters_reject_non_finite_values() {
    let name = b"value";

    // SAFETY: `name` is `name.len()` readable bytes.
    let status =
        unsafe { acacia_compute_shader_set_float(123, name.as_ptr(), name.len() as i32, f32::NAN) };
    assert_eq!(status, StatusCode::InvalidArgument);

    // SAFETY: `name` is `name.len()` readable bytes.
    let status = unsafe {
        acacia_compute_shader_set_vector(
            123,
            name.as_ptr(),
            name.len() as i32,
            0.0,
            f32::INFINITY,
            0.0,
            1.0,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn compute_shader_names_are_checked_as_buffers() {
    // SAFETY: a null name with a length is rejected before it is read.
    let status = unsafe { acacia_compute_shader_set_int(123, std::ptr::null(), 3, 1) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: null pointer with length 3");

    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        // SAFETY: a null name with length 0 is the empty name and is never read.
        let status = unsafe { acacia_compute_shader_set_int(123, std::ptr::null(), 0, 1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "invalid handle or parameter not found",
            "an empty name reaches the registry"
        );

        let name = b"main";
        // SAFETY: `name` is `name.len()` readable bytes.
        let status = unsafe {
            acacia_compute_shader_find_kernel(123, name.as_ptr(), name.len() as i32, None)
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_index: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn compute_buffer_arguments_name_the_argument() {
    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_compute_buffer_create(4, 1, 2, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_handle: null pointer");

        let handle = create_buffer(4);
        // SAFETY: a null buffer with a length is rejected before it is read.
        let status = unsafe { acacia_compute_buffer_set_data(handle, std::ptr::null(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "data_ptr: null pointer with length 4");
        // SAFETY: a null buffer with length 0 is empty and never read.
        let status = unsafe { acacia_compute_buffer_set_data(handle, std::ptr::null(), 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "invalid handle or data size mismatch",
            "an empty write reaches the size check"
        );

        assert_eq!(
            acacia_compute_buffer_get_stride(handle, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_stride: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn compute_buffer_data_copies_what_fits() {
    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        let handle = create_buffer(4);
        assert_eq!(set_data(handle, &[1, 2, 3, 4]), StatusCode::Ok);

        let mut out = [0_u8; 2];
        // SAFETY: `out` is 2 writable bytes.
        let status = unsafe { acacia_compute_buffer_get_data(handle, out.as_mut_ptr(), 2) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, [1, 2]);
        // SAFETY: a null buffer with length 0 is empty and never written.
        let status = unsafe { acacia_compute_buffer_get_data(handle, std::ptr::null_mut(), 0) };
        assert_eq!(status, StatusCode::Ok, "a null empty buffer reads nothing");

        let mut count = MaybeUninit::<i32>::uninit();
        assert_eq!(
            acacia_compute_buffer_get_count(handle, Some(&mut count)),
            StatusCode::Ok
        );
        // SAFETY: the export returned Ok, so it wrote the slot.
        assert_eq!(unsafe { count.assume_init() }, 4);
    })
    .expect("no world is bound");
}

#[test]
fn readback_ffi_requires_gpu_resources() {
    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        let buffer_handle = create_buffer(4);
        assert_eq!(set_data(buffer_handle, &[9, 8, 7, 6]), StatusCode::Ok);

        let mut readback_handle = MaybeUninit::new(0_u64);
        let status = acacia_readback_request_buffer(buffer_handle, Some(&mut readback_handle));
        assert_eq!(status, StatusCode::InternalError);
        // SAFETY: the slot starts initialized and the export only stores whole values.
        assert_eq!(unsafe { readback_handle.assume_init() }, 0);
    })
    .expect("no world is bound");
}

#[test]
fn readback_ffi_rejects_invalid_arguments() {
    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        let mut output = [0_u8; 4];

        let status = acacia_readback_request_buffer(123, None);
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_handle: null pointer");

        let mut readback_handle = MaybeUninit::<u64>::uninit();
        let status = acacia_readback_request_buffer(123, Some(&mut readback_handle));
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = acacia_readback_poll(123, None);
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_status: null pointer");

        let mut readback_status = MaybeUninit::<u8>::uninit();
        let status = acacia_readback_poll(123, Some(&mut readback_status));
        assert_eq!(status, StatusCode::InvalidArgument);

        // SAFETY: a null buffer with a length is rejected before anything is written.
        let status = unsafe { acacia_readback_get_data(123, std::ptr::null_mut(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_ptr: null pointer with length 4");

        // SAFETY: a negative length is rejected before anything is written.
        let status = unsafe { acacia_readback_get_data(123, output.as_mut_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_ptr: negative length -1");

        // SAFETY: `output` is 4 writable bytes.
        let status = unsafe { acacia_readback_get_data(123, output.as_mut_ptr(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_readback_release(123), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn readback_ffi_gpu_path_roundtrips_unaligned_buffer() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = setup_world();
    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            let buffer_handle = create_buffer(3);
            let source = [4_u8, 5, 6];
            assert_eq!(set_data(buffer_handle, &source), StatusCode::Ok);

            let mut readback_handle = MaybeUninit::<u64>::uninit();
            let status = acacia_readback_request_buffer(buffer_handle, Some(&mut readback_handle));
            assert_eq!(status, StatusCode::Ok);
            // SAFETY: the export returned Ok, so it wrote the slot.
            let readback_handle = unsafe { readback_handle.assume_init() };
            scope.with_mut(|world| assert!(world.get_resource::<GpuDevice>().is_some()));
            scope.with_mut(|world| assert!(world.get_resource::<BufferStore>().is_some()));

            // Completion is signalled by the registry's readback worker thread,
            // so a fixed spin count can exhaust before that thread is scheduled
            // when the host is saturated. Wait on a generous wall-clock deadline
            // instead; the polls below still drive device progress each pass.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            let readback_status = loop {
                scope.with_mut(|world| {
                    world
                        .resource::<GpuDevice>()
                        .poll_wait()
                        .expect("readback submission completes")
                });
                let mut polled = MaybeUninit::<u8>::uninit();
                let status = acacia_readback_poll(readback_handle, Some(&mut polled));
                assert_eq!(status, StatusCode::Ok);
                // SAFETY: the export returned Ok, so it wrote the slot.
                let polled = unsafe { polled.assume_init() };
                scope.with_mut(|world| {
                    assert!(world.get_resource::<GpuDevice>().is_some());
                    assert!(world.get_resource::<BufferStore>().is_some());
                });
                if polled != ReadbackStatus::Pending as u8 || std::time::Instant::now() >= deadline
                {
                    break polled;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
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
