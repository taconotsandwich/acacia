use acacia_ecs::World;
use acacia_gpu::compute_buffer::ComputeBufferRegistry;
use acacia_gpu::compute_shader::ComputeShaderRegistry;
use acacia_gpu::readback::ReadbackRegistry;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Mutex;

use super::errors::{BufferCallError, NO_ERROR, ShaderCallError};
use super::*;
use acacia_ffi_abi::{Out, out_value};
use acacia_gpu::ReadbackError;
use acacia_gpu::compute_buffer::ComputeDataError;
use acacia_gpu::compute_shader::{ComputeInputError, ComputeQueueError};
use acacia_gpu::engine::readback_error_code;
use acacia_rendering_ffi::readback_error::acacia_readback_last_error;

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
    let (status, handle) = out_value(|out| acacia_compute_buffer_create(count, 1, out));
    assert_eq!(status, StatusCode::Ok);
    handle
}

/// The slot of the kernel `name` of shader `handle`.
fn kernel(handle: u64, name: &str) -> (StatusCode, u32) {
    // SAFETY: `name` is `name.len()` readable bytes.
    out_value(|out| unsafe { acacia_compute_shader_kernel(handle, name.as_ptr(), name.len() as i32, out) })
}

/// The slot of the input `name` of shader `handle`.
fn input(handle: u64, name: &str) -> (StatusCode, u32) {
    // SAFETY: `name` is `name.len()` readable bytes.
    out_value(|out| unsafe { acacia_compute_shader_input(handle, name.as_ptr(), name.len() as i32, out) })
}

/// Checks that the last compute shader call kept `error` and its message.
#[track_caller]
fn assert_shader_error(status: StatusCode, error: impl Into<ShaderCallError>) {
    let error = error.into();
    assert_ne!(status, StatusCode::Ok);
    assert_eq!(acacia_compute_shader_last_error(), error.code());
    assert_eq!(peek_last_error(), error.to_string());
}

/// Checks that the last readback call kept `error` and its message.
#[track_caller]
fn assert_readback_error(status: StatusCode, error: ReadbackError) {
    assert_ne!(status, StatusCode::Ok);
    assert_eq!(acacia_readback_last_error(), readback_error_code(error));
    assert_eq!(peek_last_error(), error.to_string());
}

fn set_data(handle: u64, data: &[u8]) -> StatusCode {
    // SAFETY: `data` is `data.len()` readable bytes.
    unsafe { acacia_compute_buffer_set_data(handle, data.as_ptr(), data.len() as i32) }
}

#[test]
fn compute_shader_setters_name_a_dead_shader() {
    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        for status in [
            acacia_compute_shader_set_float(123, 123, 0, 1.0),
            acacia_compute_shader_set_int(123, 123, 0, 1),
            acacia_compute_shader_set_vector(123, 123, 0, 0.0, 1.0, 0.0, 1.0),
            acacia_compute_shader_set_buffer(123, 123, 0, 1),
        ] {
            assert_shader_error(status, ComputeInputError::InvalidShaderHandle);
        }
    })
    .expect("no world is bound");
}

#[test]
fn dispatch_rejects_empty_and_negative_group_counts_before_the_world() {
    for (x, y, z) in [(1, 0, 1), (1, 1, -4)] {
        assert_shader_error(
            acacia_compute_shader_dispatch(123, 123, 0, x, y, z),
            ComputeQueueError::EmptyGroupCount,
        );
    }
}

#[test]
fn compute_shader_names_are_checked_as_buffers() {
    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        assert_shader_error(kernel(123, "").0, ComputeQueueError::InvalidShaderHandle);
        assert_shader_error(input(123, "").0, ComputeInputError::InvalidShaderHandle);

        // SAFETY: a null name with a length is rejected before it is read.
        let (status, _) = out_value(|out| unsafe { acacia_compute_shader_kernel(123, std::ptr::null(), 3, out) });
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "name_ptr: null pointer with length 3");
        assert_eq!(acacia_compute_shader_last_error(), NO_ERROR, "no error of a shader");

        let name = b"main";
        // SAFETY: `name` is `name.len()` readable bytes.
        let status = unsafe { acacia_compute_shader_input(123, name.as_ptr(), name.len() as i32, Out::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_slot: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn compute_buffer_errors_say_which_rule_broke() {
    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        for (count, stride) in [(0, 4), (4, -1), (i32::MAX, 2)] {
            let (status, handle) = out_value(|out| acacia_compute_buffer_create(count, stride, out));
            assert_eq!((status, handle), (StatusCode::InvalidArgument, 0));
            assert_eq!(acacia_compute_buffer_last_error(), BufferCallError::InvalidSize.code());
        }
        let handle = create_buffer(4);
        assert_eq!(acacia_compute_buffer_last_error(), NO_ERROR);
        let cases = [
            (handle, ComputeDataError::DataLengthMismatch { expected: 4, found: 3 }),
            (123, ComputeDataError::InvalidBufferHandle),
        ];
        for (handle, error) in cases {
            assert_eq!(set_data(handle, &[1, 2, 3]), StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), error.to_string());
            assert_eq!(acacia_compute_buffer_last_error(), BufferCallError::Data(error).code());
        }
        assert_eq!(acacia_compute_buffer_destroy(123), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_compute_buffer_last_error(),
            BufferCallError::Data(ComputeDataError::InvalidBufferHandle).code()
        );
    })
    .expect("no world is bound");

    let mut world = World::new();
    enter_world(&mut world, |_| {
        let (status, _) = out_value(|out| acacia_compute_buffer_create(1, 1, out));
        assert_eq!(status, StatusCode::InternalError);
        assert_eq!(
            acacia_compute_buffer_last_error(),
            BufferCallError::MissingRegistry.code()
        );
        assert_shader_error(
            kernel(1, "main").0,
            ShaderCallError::MissingResource("ComputeShaderRegistry"),
        );
    })
    .expect("no world is bound");
}

#[test]
fn compute_buffer_arguments_name_the_argument() {
    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_compute_buffer_create(4, 1, Out::null()),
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
            "the compute buffer holds 4 bytes, and the data is 0",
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
        assert_readback_error(status, ReadbackError::ReadbackUnavailable);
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
        assert_readback_error(status, ReadbackError::SourceDestroyed);

        let (mut polled, mut error) = (0, 0);
        let status = acacia_readback_poll(123, Out::null(), Out::from(&mut error));
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_status: null pointer");
        assert_eq!(acacia_readback_last_error(), NO_ERROR, "no error of a readback");
        let status = acacia_readback_poll(123, Out::from(&mut polled), Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_error: null pointer");

        let status = acacia_readback_poll(123, Out::from(&mut polled), Out::from(&mut error));
        assert_readback_error(status, ReadbackError::AlreadyReleased);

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
        assert_readback_error(status, ReadbackError::AlreadyReleased);
        assert_readback_error(acacia_readback_release(123), ReadbackError::AlreadyReleased);
        // SAFETY: `output` is 4 writable bytes.
        let status = unsafe { acacia_compute_buffer_get_data(123, output.as_mut_ptr(), 4) };
        assert_readback_error(status, ReadbackError::SourceDestroyed);
    })
    .expect("no world is bound");
}

#[test]
fn readback_request_texture_validates_arguments_and_requires_gpu_resources() {
    use acacia_gpu::TextureFormat;
    use acacia_gpu::runtime_render_texture::RuntimeRenderTextureRegistry;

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

        let mut request =
            |texture| acacia_readback_request_texture(texture, Out::from(&mut handle), Out::from(&mut byte_len));
        assert_readback_error(request(123), ReadbackError::ReadbackUnavailable);

        let rt_handle = scope.with_mut(|world| {
            let mut reg = RuntimeRenderTextureRegistry::new();
            let h = reg.create(4, 2, TextureFormat::Rgba8UnormSrgb).unwrap();
            world.insert_resource(reg);
            h.value()
        });
        assert_readback_error(request(999_999), ReadbackError::SourceDestroyed);
        // A live texture in a world without the queue.
        assert_readback_error(request(rt_handle), ReadbackError::ReadbackUnavailable);

        scope.with_mut(|world| {
            let h = acacia_rhi::Handle::from_bits(rt_handle).unwrap();
            let mut runtime_render_texture_registry = world.resource_mut::<RuntimeRenderTextureRegistry>();
            let rt = runtime_render_texture_registry.get_mut(h).unwrap();
            acacia_gpu::engine::RuntimeRenderTextureState::of_mut(rt).sample_count = 4;
        });
        assert_readback_error(request(rt_handle), ReadbackError::MultisampledTexture);
        assert_eq!((handle, byte_len), (0, 0));
    })
    .expect("no world is bound");
}

#[test]
fn a_failed_readback_says_why_when_polled_and_read() {
    let mut world = setup_world();
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |scope| {
        let handle = scope.with_mut(|world| world.resource_mut::<ReadbackRegistry>().request_pending());
        let mut output = [0_u8; 4];
        // SAFETY: `output` is 4 writable bytes.
        let status = unsafe { acacia_readback_get_data(handle.value(), output.as_mut_ptr(), 4) };
        assert_readback_error(status, ReadbackError::NotReady);
        let poll = || {
            let (mut polled, mut error) = (9, 9);
            assert_eq!(
                acacia_readback_poll(handle.value(), Out::from(&mut polled), Out::from(&mut error)),
                StatusCode::Ok
            );
            (polled, error)
        };
        assert_eq!(poll(), (0, NO_ERROR));

        scope.with_mut(|world| {
            assert!(
                world
                    .resource_mut::<ReadbackRegistry>()
                    .fail(handle, ReadbackError::GpuFailure)
            );
        });
        assert_eq!(poll(), (2, readback_error_code(ReadbackError::GpuFailure)));
        // SAFETY: `output` is 4 writable bytes.
        let status = unsafe { acacia_readback_get_data(handle.value(), output.as_mut_ptr(), 4) };
        assert_readback_error(status, ReadbackError::GpuFailure);
    })
    .expect("no world is bound");
}

#[test]
fn dispatches_check_their_kernel_and_arguments_before_queueing() {
    use acacia_gpu::compute_shader::dispatch::ComputeDispatchQueue;

    let mut world = setup_world();
    world.insert_resource(ComputeDispatchQueue::new());
    let (shader, other) = {
        let mut shaders = world.resource_mut::<ComputeShaderRegistry>();
        (
            shaders.register_package(kernel_package()).value(),
            shaders.register_package(kernel_package()).value(),
        )
    };
    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |scope| {
        let (status, slot) = kernel(shader, "main");
        assert_eq!((status, slot), (StatusCode::Ok, 0));
        assert_shader_error(
            kernel(shader, "missing").0,
            ComputeQueueError::KernelNotFound {
                name: "missing".to_string(),
            },
        );
        assert_shader_error(
            input(shader, "missing").0,
            ComputeInputError::InputNotFound {
                name: "missing".to_string(),
            },
        );

        let (status, args) = out_value(|out| acacia_compute_buffer_create(3, 4, out));
        assert_eq!(status, StatusCode::Ok);
        let indirect =
            |owner, buffer, offset| acacia_compute_shader_dispatch_indirect(shader, owner, slot, buffer, offset);
        assert_shader_error(
            acacia_compute_shader_dispatch_indirect(123, 123, 0, args, 0),
            ComputeQueueError::InvalidShaderHandle,
        );
        assert_shader_error(indirect(other, args, 0), ComputeQueueError::ForeignKernel);
        assert_shader_error(
            acacia_compute_shader_dispatch(shader, other, slot, 1, 1, 1),
            ComputeQueueError::ForeignKernel,
        );
        assert_shader_error(indirect(shader, 123, 0), ComputeQueueError::InvalidIndirectBuffer);
        assert_shader_error(
            indirect(shader, args, 2),
            ComputeQueueError::MisalignedIndirectOffset { offset: 2 },
        );
        assert_shader_error(
            indirect(shader, args, 4),
            ComputeQueueError::IndirectArgumentsOutOfRange { offset: 4, size: 12 },
        );
        assert_eq!(indirect(shader, args, 0), StatusCode::Ok);
        assert_eq!(acacia_compute_shader_last_error(), NO_ERROR);
        scope.with_mut(|world| assert_eq!(world.resource_mut::<ComputeDispatchQueue>().drain().len(), 1));
    })
    .expect("no world is bound");
}

#[test]
fn set_texture_and_set_storage_texture_enforce_rules_and_preserve_prior_bindings() {
    use std::sync::Arc;

    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
    use acacia_core::{AssetId, TextureRef};
    use acacia_ffi_abi::In;
    use acacia_gpu::TextureFormat;
    use acacia_gpu::api::{ShaderArtifactPackage, ShaderEntryPoint};
    use acacia_gpu::compute_shader::dispatch::ComputeDispatchQueue;
    use acacia_gpu::compute_shader::{
        ComputeKernelDescriptor, ComputeShaderMetadata, ComputeShaderPackage, ComputeStorageTextureLayout,
        ComputeTextureLayout,
    };
    use acacia_gpu::runtime_render_texture::RuntimeRenderTextureRegistry;
    use acacia_rhi::{
        ArtifactFormatId, BackendId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage,
        TextureSampleClass,
    };
    use acacia_scripting_core::types::FfiTextureRef;

    let mut world = setup_world();
    world.insert_resource(ComputeDispatchQueue::new());
    let mut runtime_render_textures = RuntimeRenderTextureRegistry::new();
    let rt_rgba16 = runtime_render_textures
        .create(4, 4, TextureFormat::Rgba16Float)
        .unwrap();
    let rt_rgba32 = runtime_render_textures
        .create(4, 4, TextureFormat::Rgba32Float)
        .unwrap();
    let rt_msaa = runtime_render_textures
        .create_checked(4, 4, TextureFormat::Rgba16Float, 4)
        .unwrap();
    world.insert_resource(runtime_render_textures);

    let shader_pkg = {
        let shader = ShaderArtifactPackage::new(
            vec![ShaderDescriptor {
                label: None,
                package_digest: [3; 32],
                artifact_digest: [3; 32],
                interface_digest: [3; 32],
                artifact: ShaderArtifact {
                    backend: BackendId::WGPU,
                    format: ArtifactFormatId::new(1).unwrap(),
                    payload: Arc::from([]),
                    backend_abi: Arc::from([]),
                },
            }],
            vec![ShaderEntryPoint {
                stage: ShaderStage::Compute,
                name: "main".to_string(),
                id: ShaderEntryPointId::new(1, 1).unwrap(),
            }],
            Vec::new(),
        )
        .unwrap();
        let metadata = ComputeShaderMetadata::new(
            vec![ComputeKernelDescriptor {
                name: "main".to_string(),
                workgroup_size: [1, 1, 1],
                bindings: vec![0, 1],
            }],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            vec![ComputeTextureLayout {
                name: "source".to_string(),
                binding: 0,
                sample_type: TextureSampleClass::Float,
            }],
            vec![ComputeStorageTextureLayout {
                name: "target".to_string(),
                binding: 1,
                format: TextureFormat::Rgba16Float,
            }],
            0,
        )
        .unwrap();
        ComputeShaderPackage::new(shader, metadata).unwrap()
    };
    let shader = world
        .resource_mut::<ComputeShaderRegistry>()
        .register_package(shader_pkg);

    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |scope| {
        let shader_bits = shader.value();
        let named = |name| {
            let (status, slot) = input(shader_bits, name);
            assert_eq!(status, StatusCode::Ok);
            slot
        };
        let (source, target) = (named("source"), named("target"));
        let main = kernel(shader_bits, "main").1;
        let set_texture = |slot, texture: TextureRef| {
            let texture = FfiTextureRef::from(texture);
            acacia_compute_shader_set_texture(shader_bits, shader_bits, slot, In::from(&texture))
        };
        let set_storage =
            |slot, texture| acacia_compute_shader_set_storage_texture(shader_bits, shader_bits, slot, texture);
        let not_set = |name: &str| ComputeQueueError::InputNotSet { name: name.to_string() };

        // Dispatches refuse an unset input when they are queued.
        let (status, args) = out_value(|out| acacia_compute_buffer_create(3, 4, out));
        assert_eq!(status, StatusCode::Ok);
        let dispatch = || acacia_compute_shader_dispatch(shader_bits, shader_bits, main, 1, 1, 1);
        let dispatch_indirect = || acacia_compute_shader_dispatch_indirect(shader_bits, shader_bits, main, args, 0);
        assert_shader_error(dispatch(), not_set("source"));
        assert_shader_error(dispatch_indirect(), not_set("source"));

        // A null pointer and a malformed FfiTextureRef are refused at the boundary.
        assert_eq!(
            acacia_compute_shader_set_texture(shader_bits, shader_bits, source, None),
            StatusCode::InvalidArgument
        );
        let malformed = FfiTextureRef {
            kind: 99,
            _pad: [0; 7],
            handle: 0,
            asset_id: [0; 16],
        };
        assert_eq!(
            acacia_compute_shader_set_texture(shader_bits, shader_bits, source, In::from(&malformed)),
            StatusCode::InvalidArgument
        );

        let runtime_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(17));
        assert_eq!(set_texture(source, runtime_ref), StatusCode::Ok);
        let asset_ref = texture_ref_from_parts(TextureRefParts::Texture(AssetId::new()));
        assert_eq!(set_texture(source, asset_ref), StatusCode::Ok);
        assert_shader_error(dispatch(), not_set("target"));
        assert_eq!(set_storage(target, rt_rgba16.value()), StatusCode::Ok);
        assert_eq!(dispatch(), StatusCode::Ok);
        assert_eq!(dispatch_indirect(), StatusCode::Ok);

        let mismatch = |name: &str, expected| ComputeInputError::InputTypeMismatch {
            name: name.to_string(),
            expected,
        };
        let target_name = || "target".to_string();
        assert_shader_error(
            set_texture(target, runtime_ref),
            mismatch("target", "a sampled texture"),
        );
        assert_shader_error(
            set_texture(source, TextureRef::nil()),
            ComputeInputError::NilTexture {
                name: "source".to_string(),
            },
        );
        assert_shader_error(
            set_storage(source, rt_rgba16.value()),
            mismatch("source", "a storage texture"),
        );
        assert_shader_error(
            set_storage(target, rt_rgba32.value()),
            ComputeInputError::StorageFormatMismatch {
                name: target_name(),
                expected: TextureFormat::Rgba16Float,
                found: TextureFormat::Rgba32Float,
            },
        );
        assert_shader_error(
            set_storage(target, rt_msaa.value()),
            ComputeInputError::MultisampledStorageTexture { name: target_name() },
        );
        assert_shader_error(
            set_storage(target, 999_999),
            ComputeInputError::InvalidRenderTexture { name: target_name() },
        );
        assert_shader_error(
            acacia_compute_shader_set_float(shader_bits, shader_bits, source, 1.0),
            mismatch("source", "a number in the uniform block"),
        );
        assert_shader_error(
            acacia_compute_shader_set_buffer(shader_bits, shader_bits, source, args),
            mismatch("source", "a storage buffer"),
        );
        assert_shader_error(
            acacia_compute_shader_set_float(shader_bits, 123, source, 1.0),
            ComputeInputError::ForeignInput,
        );

        // Previous bindings remained untouched after every refusal.
        scope.with_mut(|world| {
            let reg = world.resource::<ComputeShaderRegistry>();
            let entry = reg.get(shader).unwrap();
            assert_eq!(entry.texture_bindings.get("source").unwrap().texture, asset_ref);
            assert_eq!(entry.storage_texture_bindings.get("target"), Some(&rt_rgba16.value()));
        });

        // Destroying the shader releases it at frame end; then both setters
        // refuse its dead handle.
        assert_eq!(acacia_compute_shader_destroy(shader.value()), StatusCode::Ok);
        scope.with_mut(acacia_gpu::plugin::drain_dropped_compute_objects_system);
        assert_shader_error(set_texture(source, runtime_ref), ComputeInputError::InvalidShaderHandle);
        assert_shader_error(
            set_storage(target, rt_rgba16.value()),
            ComputeInputError::InvalidShaderHandle,
        );
    })
    .expect("no world is bound");
}

/// A package of one kernel, `main`, with no bindings.
fn kernel_package() -> acacia_gpu::compute_shader::ComputeShaderPackage {
    use std::sync::Arc;

    use acacia_gpu::api::{ShaderArtifactPackage, ShaderEntryPoint};
    use acacia_gpu::compute_shader::{ComputeKernelDescriptor, ComputeShaderMetadata, ComputeShaderPackage};
    use acacia_rhi::{ArtifactFormatId, BackendId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage};

    let shader = ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [11; 32],
            artifact_digest: [11; 32],
            interface_digest: [11; 32],
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::new(1).unwrap(),
                payload: Arc::from([]),
                backend_abi: Arc::from([]),
            },
        }],
        vec![ShaderEntryPoint {
            stage: ShaderStage::Compute,
            name: "main".to_string(),
            id: ShaderEntryPointId::new(1, 1).unwrap(),
        }],
        Vec::new(),
    )
    .unwrap();
    let metadata = ComputeShaderMetadata::new(
        vec![ComputeKernelDescriptor {
            name: "main".to_string(),
            workgroup_size: [1, 1, 1],
            bindings: Vec::new(),
        }],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        0,
    )
    .unwrap();
    ComputeShaderPackage::new(shader, metadata).unwrap()
}

#[test]
fn shader_destroyed_after_a_dispatch_lives_until_frame_end() {
    use acacia_gpu::compute_shader::dispatch::ComputeDispatchQueue;

    let mut world = setup_world();
    world.insert_resource(ComputeDispatchQueue::new());
    let shader = world
        .resource_mut::<ComputeShaderRegistry>()
        .register_package(kernel_package());

    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    enter_world(&mut world, |scope| {
        // A script dispatches and disposes the shader in one frame.
        assert_eq!(
            acacia_compute_shader_dispatch(shader.value(), shader.value(), 0, 2, 1, 1),
            StatusCode::Ok
        );
        assert_eq!(acacia_compute_shader_destroy(shader.value()), StatusCode::Ok);

        // The dispatch runs later in the frame, against a live shader.
        scope.with_mut(|world| {
            let queued = world.resource_mut::<ComputeDispatchQueue>().drain();
            assert_eq!(queued.len(), 1);
            assert_eq!(queued[0].shader_handle, shader);
            let checked = world
                .resource::<ComputeShaderRegistry>()
                .check_kernel(queued[0].shader_handle, queued[0].kernel);
            assert!(
                checked.is_ok(),
                "a shader destroyed after a dispatch must stay live until the dispatch runs: {checked:?}"
            );
        });

        // Frame end releases it.
        scope.with_mut(acacia_gpu::plugin::drain_dropped_compute_objects_system);
        scope.with_mut(|world| {
            assert!(world.resource::<ComputeShaderRegistry>().get(shader).is_none());
        });
        assert_eq!(
            acacia_compute_shader_destroy(shader.value()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "invalid compute shader handle");
    })
    .expect("no world is bound");
}

#[test]
fn off_thread_compute_destroy_and_readback_release_route_to_owning_world() {
    let mut world_a = setup_world();
    let mut world_b = setup_world();

    let shader_a = world_a
        .resource_mut::<ComputeShaderRegistry>()
        .register_package(kernel_package());
    let shader_b = world_b
        .resource_mut::<ComputeShaderRegistry>()
        .register_package(kernel_package());
    let rb_a = world_a.resource_mut::<ReadbackRegistry>().request_pending();
    let rb_b = world_b.resource_mut::<ReadbackRegistry>().request_pending();

    let _lock = WORLD_PTR_LOCK.lock().unwrap();
    let buf_a = enter_world(&mut world_a, |_| create_buffer(8)).expect("no world is bound");
    let buf_b = enter_world(&mut world_b, |_| create_buffer(8)).expect("no world is bound");

    let (s_sh, s_buf, s_rb, s_bogus_sh, s_bogus_buf, s_bogus_rb) = std::thread::spawn(move || {
        (
            acacia_compute_shader_destroy(shader_a.value()),
            acacia_compute_buffer_destroy(buf_a),
            acacia_readback_release(rb_a.value()),
            acacia_compute_shader_destroy(1 << 32),
            acacia_compute_buffer_destroy(1 << 32),
            acacia_readback_release(1 << 32),
        )
    })
    .join()
    .unwrap();
    assert_eq!((s_sh, s_buf, s_rb), (StatusCode::Ok, StatusCode::Ok, StatusCode::Ok));
    assert_eq!(
        (s_bogus_sh, s_bogus_buf, s_bogus_rb),
        (
            StatusCode::InternalError,
            StatusCode::InternalError,
            StatusCode::InternalError
        )
    );

    acacia_gpu::plugin::drain_dropped_compute_objects_system(&mut world_b);
    assert!(world_b.resource::<ComputeShaderRegistry>().get(shader_b).is_some());
    assert!(
        world_b
            .resource::<ComputeBufferRegistry>()
            .get(acacia_rhi::Handle::from_bits(buf_b).unwrap())
            .is_some()
    );
    assert!(world_b.resource::<ReadbackRegistry>().status(rb_b).is_some());

    acacia_gpu::plugin::drain_dropped_compute_objects_system(&mut world_a);
    assert!(world_a.resource::<ComputeShaderRegistry>().get(shader_a).is_none());
    assert!(
        world_a
            .resource::<ComputeBufferRegistry>()
            .get(acacia_rhi::Handle::from_bits(buf_a).unwrap())
            .is_none()
    );
    assert!(world_a.resource::<ReadbackRegistry>().status(rb_a).is_none());

    drop(world_b);
    let (late_sh, late_buf, late_rb) = std::thread::spawn(move || {
        (
            acacia_compute_shader_destroy(shader_b.value()),
            acacia_compute_buffer_destroy(buf_b),
            acacia_readback_release(rb_b.value()),
        )
    })
    .join()
    .unwrap();
    assert_eq!(
        (late_sh, late_buf, late_rb),
        (StatusCode::Ok, StatusCode::Ok, StatusCode::Ok)
    );
}

/// The members of the C# enum `source` holds, each with its number.
fn managed_members(source: &str) -> Vec<(&str, u8)> {
    source
        .lines()
        .filter_map(|line| line.trim().strip_suffix(',')?.split_once(" = "))
        .map(|(name, number)| (name, number.parse().unwrap()))
        .collect()
}

#[test]
fn errors_have_the_numbers_of_their_managed_names() {
    use acacia_gpu::TextureFormat;
    use acacia_gpu::compute_shader::ComputeShaderPackageError;
    use acacia_shader::ComputePackageError;

    let name = String::new;
    let shader_errors: Vec<(&str, ShaderCallError)> = vec![
        ("MissingResource", ShaderCallError::MissingResource("")),
        ("ShaderNotLoaded", ShaderCallError::ShaderNotLoaded),
        (
            "NotComputeShader",
            ComputePackageError::MissingComputeMetadata { shader: name() }.into(),
        ),
        (
            "PackageUnavailable",
            ComputePackageError::Package(ComputeShaderPackageError::DuplicateName { name: name() }).into(),
        ),
        ("ModuleNotCreated", ShaderCallError::ModuleNotCreated(name())),
        ("InvalidShaderHandle", ComputeQueueError::InvalidShaderHandle.into()),
        (
            "KernelNotFound",
            ComputeQueueError::KernelNotFound { name: name() }.into(),
        ),
        ("ForeignKernel", ComputeQueueError::ForeignKernel.into()),
        (
            "InputNotFound",
            ComputeInputError::InputNotFound { name: name() }.into(),
        ),
        ("ForeignInput", ComputeInputError::ForeignInput.into()),
        (
            "InputTypeMismatch",
            ComputeInputError::InputTypeMismatch {
                name: name(),
                expected: "",
            }
            .into(),
        ),
        (
            "NonFiniteValue",
            ComputeInputError::NonFiniteValue { name: name() }.into(),
        ),
        (
            "InvalidBuffer",
            ComputeInputError::InvalidBuffer { name: name() }.into(),
        ),
        ("NilTexture", ComputeInputError::NilTexture { name: name() }.into()),
        (
            "StorageFormatMismatch",
            ComputeInputError::StorageFormatMismatch {
                name: name(),
                expected: TextureFormat::R32Float,
                found: TextureFormat::Rgba8Unorm,
            }
            .into(),
        ),
        (
            "MultisampledStorageTexture",
            ComputeInputError::MultisampledStorageTexture { name: name() }.into(),
        ),
        (
            "InvalidRenderTexture",
            ComputeInputError::InvalidRenderTexture { name: name() }.into(),
        ),
        ("EmptyGroupCount", ComputeQueueError::EmptyGroupCount.into()),
        ("InputNotSet", ComputeQueueError::InputNotSet { name: name() }.into()),
        ("InvalidIndirectBuffer", ComputeQueueError::InvalidIndirectBuffer.into()),
        (
            "MisalignedIndirectOffset",
            ComputeQueueError::MisalignedIndirectOffset { offset: 2 }.into(),
        ),
        (
            "IndirectArgumentsOutOfRange",
            ComputeQueueError::IndirectArgumentsOutOfRange { offset: 4, size: 4 }.into(),
        ),
    ];
    let shader_numbers: Vec<_> = shader_errors
        .iter()
        .map(|(name, error)| (*name, error.code()))
        .collect();
    assert_eq!(
        shader_numbers,
        managed_members(include_str!(
            "../../../../../dotnet/Acacia/Engine/Compute/ComputeShaderError.cs"
        ))
    );
    assert_eq!(
        ShaderCallError::from(ComputeInputError::InvalidShaderHandle).code(),
        ShaderCallError::from(ComputeQueueError::InvalidShaderHandle).code()
    );

    let buffer_numbers = [
        ("MissingResource", BufferCallError::MissingRegistry.code()),
        ("InvalidSize", BufferCallError::InvalidSize.code()),
        (
            "InvalidBufferHandle",
            BufferCallError::Data(ComputeDataError::InvalidBufferHandle).code(),
        ),
        (
            "DataLengthMismatch",
            BufferCallError::Data(ComputeDataError::DataLengthMismatch { expected: 1, found: 2 }).code(),
        ),
    ];
    assert_eq!(
        buffer_numbers.to_vec(),
        managed_members(include_str!(
            "../../../../../dotnet/Acacia/Engine/Compute/ComputeBufferError.cs"
        ))
    );

    let readback_numbers: Vec<_> = [
        ("ReadbackUnavailable", ReadbackError::ReadbackUnavailable),
        ("SourceDestroyed", ReadbackError::SourceDestroyed),
        ("MultisampledTexture", ReadbackError::MultisampledTexture),
        ("UnsupportedFormat", ReadbackError::UnsupportedFormat),
        ("UnsupportedSize", ReadbackError::UnsupportedSize),
        ("ScreenNotCopyable", ReadbackError::ScreenNotCopyable),
        ("GpuFailure", ReadbackError::GpuFailure),
        ("WorkerUnavailable", ReadbackError::WorkerUnavailable),
        ("NotReady", ReadbackError::NotReady),
        ("AlreadyReleased", ReadbackError::AlreadyReleased),
        ("TextureNotCreated", ReadbackError::TextureNotCreated),
    ]
    .into_iter()
    .map(|(name, error)| (name, readback_error_code(error)))
    .collect();
    assert_eq!(
        readback_numbers,
        managed_members(include_str!(
            "../../../../../dotnet/Acacia/Engine/Rendering/ReadbackError.cs"
        ))
    );
}
