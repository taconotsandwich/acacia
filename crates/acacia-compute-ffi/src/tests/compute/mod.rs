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

        // Missing RuntimeRenderTextureRegistry yields InternalError.
        assert_eq!(
            acacia_readback_request_texture(123, Out::from(&mut handle), Out::from(&mut byte_len)),
            StatusCode::InternalError
        );

        let rt_handle = scope.with_mut(|world| {
            let mut reg = RuntimeRenderTextureRegistry::new();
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

        // Multisampled RuntimeRenderTexture is rejected with InvalidArgument.
        scope.with_mut(|world| {
            let h = acacia_rhi::Handle::from_bits(rt_handle).unwrap();
            let mut runtime_render_texture_registry = world.resource_mut::<RuntimeRenderTextureRegistry>();
            let rt = runtime_render_texture_registry.get_mut(h).unwrap();
            acacia_gpu::engine::RuntimeRenderTextureState::of_mut(rt).sample_count = 4;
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
        let source = b"source";
        let target = b"target";

        // Rule 3: dispatch and dispatch_indirect refuse unbound textures at queue time.
        let (status, args) = out_value(|out| acacia_compute_buffer_create(3, 4, 1, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_compute_shader_dispatch(shader.value(), 0, 1, 1, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "missing texture binding 'source'");
        assert_eq!(
            acacia_compute_shader_dispatch_indirect(shader.value(), 0, args, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "missing texture binding 'source'");

        // Null pointer and malformed FfiTextureRef rejected at boundary.
        // SAFETY: null pointer rejected by `texture_ref`.
        let status =
            unsafe { acacia_compute_shader_set_texture(shader.value(), source.as_ptr(), source.len() as i32, None) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let malformed = FfiTextureRef {
            kind: 99,
            _pad: [0; 7],
            handle: 0,
            asset_id: [0; 16],
        };
        // SAFETY: `source` and `malformed` are valid.
        let status = unsafe {
            acacia_compute_shader_set_texture(
                shader.value(),
                source.as_ptr(),
                source.len() as i32,
                In::from(&malformed),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        // Bind a valid TextureRef (runtime and asset kinds).
        let runtime_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(17));
        let runtime_ffi = FfiTextureRef::from(runtime_ref);
        // SAFETY: `source` and `runtime_ffi` are valid.
        let status = unsafe {
            acacia_compute_shader_set_texture(
                shader.value(),
                source.as_ptr(),
                source.len() as i32,
                In::from(&runtime_ffi),
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let asset_ref = texture_ref_from_parts(TextureRefParts::Texture(AssetId::new()));
        let asset_ffi = FfiTextureRef::from(asset_ref);
        // SAFETY: `source` and `asset_ffi` are valid.
        let status = unsafe {
            acacia_compute_shader_set_texture(
                shader.value(),
                source.as_ptr(),
                source.len() as i32,
                In::from(&asset_ffi),
            )
        };
        assert_eq!(status, StatusCode::Ok);

        // Rule 3: missing storage texture still blocks dispatch.
        assert_eq!(
            acacia_compute_shader_dispatch(shader.value(), 0, 1, 1, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "missing storage texture binding 'target'");

        // Valid storage texture binding succeeds and unblocks dispatch.
        // SAFETY: `target` is valid UTF-8.
        let status = unsafe {
            acacia_compute_shader_set_storage_texture(
                shader.value(),
                target.as_ptr(),
                target.len() as i32,
                rt_rgba16.value(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_compute_shader_dispatch(shader.value(), 0, 1, 1, 1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_compute_shader_dispatch_indirect(shader.value(), 0, args, 0),
            StatusCode::Ok
        );

        // Rule 2 refusals on set_texture.
        // SAFETY: `target` and `runtime_ffi` are valid.
        let status = unsafe {
            acacia_compute_shader_set_texture(
                shader.value(),
                target.as_ptr(),
                target.len() as i32,
                In::from(&runtime_ffi),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "compute shader has no sampled texture binding 'target'"
        );

        let nil_ffi = FfiTextureRef::from(TextureRef::nil());
        // SAFETY: `source` and `nil_ffi` are valid.
        let status = unsafe {
            acacia_compute_shader_set_texture(shader.value(), source.as_ptr(), source.len() as i32, In::from(&nil_ffi))
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "texture binding 'source' cannot be nil");

        // Rule 2 refusals on set_storage_texture.
        // SAFETY: `source` is valid.
        let status = unsafe {
            acacia_compute_shader_set_storage_texture(
                shader.value(),
                source.as_ptr(),
                source.len() as i32,
                rt_rgba16.value(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "compute shader has no storage texture binding 'source'"
        );

        // SAFETY: `target` is valid.
        let status = unsafe {
            acacia_compute_shader_set_storage_texture(
                shader.value(),
                target.as_ptr(),
                target.len() as i32,
                rt_rgba32.value(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert!(peek_last_error().contains("Rgba16Float"));
        assert!(peek_last_error().contains("Rgba32Float"));

        // SAFETY: `target` is valid.
        let status = unsafe {
            acacia_compute_shader_set_storage_texture(
                shader.value(),
                target.as_ptr(),
                target.len() as i32,
                rt_msaa.value(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "storage texture binding 'target' takes a single-sample texture"
        );

        // SAFETY: `target` is valid.
        let status = unsafe {
            acacia_compute_shader_set_storage_texture(shader.value(), target.as_ptr(), target.len() as i32, 999_999)
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "invalid render texture handle for storage texture binding 'target'"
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
        // SAFETY: `source` and `runtime_ffi` are valid.
        let status = unsafe {
            acacia_compute_shader_set_texture(
                shader.value(),
                source.as_ptr(),
                source.len() as i32,
                In::from(&runtime_ffi),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "invalid compute shader handle");

        // SAFETY: `target` is valid.
        let status = unsafe {
            acacia_compute_shader_set_storage_texture(
                shader.value(),
                target.as_ptr(),
                target.len() as i32,
                rt_rgba16.value(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "invalid compute shader handle");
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
            acacia_compute_shader_dispatch(shader.value(), 0, 2, 1, 1),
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
                .check_kernel(queued[0].shader_handle, queued[0].kernel_index);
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
