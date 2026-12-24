use acacia_ecs::World;
use acacia_gpu::compute_buffer::ComputeBufferRegistry;
use acacia_gpu::compute_shader::ComputeShaderRegistry;
use acacia_gpu::readback::ReadbackRegistry;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Mutex;

use super::*;
use acacia_ffi_abi::{Out, out_value};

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
    let (status, handle) = out_value(|out| acacia_compute_buffer_create(count, 1, 2, out));
    assert_eq!(status, StatusCode::Ok);
    handle
}

fn set_data(handle: u64, data: &[u8]) -> StatusCode {
    // SAFETY: `data` is `data.len()` readable bytes.
    unsafe { acacia_compute_buffer_set_data(handle, data.as_ptr(), data.len() as i32) }
}

#[test]
fn compute_shader_uniform_setters_reject_non_finite_values() {
    let name = b"value";
    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        // SAFETY: `name` is `name.len()` readable bytes.
        let status = unsafe { acacia_compute_shader_set_float(123, name.as_ptr(), name.len() as i32, f32::NAN) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "compute shader parameter values must be finite");

        // SAFETY: `name` is `name.len()` readable bytes.
        let status = unsafe {
            acacia_compute_shader_set_vector(123, name.as_ptr(), name.len() as i32, 0.0, f32::INFINITY, 0.0, 1.0)
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "compute shader parameter values must be finite");

        // SAFETY: `name` is `name.len()` readable bytes.
        let status = unsafe { acacia_compute_shader_set_int(123, name.as_ptr(), name.len() as i32, 1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "invalid compute shader handle");
    })
    .expect("no world is bound");
}

#[test]
fn dispatch_rejects_empty_and_negative_group_counts_before_the_world() {
    assert_eq!(
        acacia_compute_shader_dispatch(123, 0, 1, 0, 1),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "dispatch workgroup counts must be positive");
    assert_eq!(
        acacia_compute_shader_dispatch(123, 0, 1, 1, -4),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "dispatch workgroup counts must be positive");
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
            "invalid compute shader handle",
            "an empty name reaches the registry"
        );

        let name = b"main";
        // SAFETY: `name` is `name.len()` readable bytes.
        let status = unsafe { acacia_compute_shader_find_kernel(123, name.as_ptr(), name.len() as i32, Out::null()) };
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
            acacia_compute_buffer_create(4, 1, 2, Out::null()),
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
            acacia_compute_buffer_get_stride(handle, Out::null()),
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

        let mut count = 0_i32;
        assert_eq!(
            acacia_compute_buffer_get_count(handle, Out::from(&mut count)),
            StatusCode::Ok
        );
        assert_eq!(count, 4);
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

        let mut readback_handle = 0_u64;
        let status = acacia_readback_request_buffer(buffer_handle, Out::from(&mut readback_handle));
        assert_eq!(status, StatusCode::InternalError);
        assert_eq!(readback_handle, 0);
    })
    .expect("no world is bound");
}

#[test]
fn readback_ffi_rejects_invalid_arguments() {
    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        let mut output = [0_u8; 4];

        let status = acacia_readback_request_buffer(123, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_handle: null pointer");

        let (status, _) = out_value(|out| acacia_readback_request_buffer(123, out));
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = acacia_readback_poll(123, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_status: null pointer");

        let (status, _) = out_value(|out| acacia_readback_poll(123, out));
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
fn readback_request_texture_validates_arguments_and_requires_gpu_resources() {
    use acacia_gpu::TextureFormat;
    use acacia_gpu::render_texture::RenderTextureRegistry;

    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |scope| {
        let mut handle = 0_u64;
        let mut byte_len = 0_i32;
        assert_eq!(
            acacia_readback_request_texture(123, Out::null(), Out::from(&mut byte_len)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_handle: null pointer");
        assert_eq!(
            acacia_readback_request_texture(123, Out::from(&mut handle), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_byte_length: null pointer");

        // Missing RenderTextureRegistry yields InternalError.
        assert_eq!(
            acacia_readback_request_texture(123, Out::from(&mut handle), Out::from(&mut byte_len)),
            StatusCode::InternalError
        );

        let rt_handle = scope.with_mut(|world| {
            let mut reg = RenderTextureRegistry::new();
            let h = reg.create(4, 2, TextureFormat::Rgba8UnormSrgb).unwrap();
            world.insert_resource(reg);
            h.value()
        });

        // Unknown handle yields InvalidArgument.
        assert_eq!(
            acacia_readback_request_texture(999_999, Out::from(&mut handle), Out::from(&mut byte_len)),
            StatusCode::InvalidArgument
        );

        // Valid handle without GpuDevice / TextureStore yields InternalError.
        assert_eq!(
            acacia_readback_request_texture(rt_handle, Out::from(&mut handle), Out::from(&mut byte_len)),
            StatusCode::InternalError
        );
        assert_eq!(handle, 0);
        assert_eq!(byte_len, 0);

        // Multisampled RenderTexture is rejected with InvalidArgument.
        scope.with_mut(|world| {
            let h = acacia_rhi::Handle::from_bits(rt_handle).unwrap();
            let mut render_texture_registry = world.resource_mut::<RenderTextureRegistry>();
            let rt = render_texture_registry.get_mut(h).unwrap();
            acacia_gpu::engine::RenderTextureState::of_mut(rt).sample_count = 4;
        });
        assert_eq!(
            acacia_readback_request_texture(rt_handle, Out::from(&mut handle), Out::from(&mut byte_len)),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn indirect_dispatch_checks_its_kernel_before_queueing() {
    assert_eq!(
        acacia_compute_shader_dispatch_indirect(123, -1, 0, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "negative kernel index");

    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        let (status, args) = out_value(|out| acacia_compute_buffer_create(3, 4, 1, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_compute_shader_dispatch_indirect(123, 0, args, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "invalid compute shader handle");
    })
    .expect("no world is bound");
}
