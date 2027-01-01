use std::sync::Arc;

use acacia_gpu::api::{ShaderArtifactPackage, ShaderEntryPoint};
use acacia_gpu::{ComputeKernelDescriptor, ComputeShaderMetadata, ComputeUniformField, ComputeUniformLayout};
use acacia_rhi::{ArtifactFormatId, BackendId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage};
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{Update, script};

use super::*;
use crate::script::ComputeShader;

/// A one-kernel `main` package with a 16-byte uniform block holding `fields`.
/// Its artifact is a placeholder: nothing here creates its shader module.
fn package(fields: Vec<ComputeUniformField>) -> ComputeShaderPackage {
    let shader = ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [1; 32],
            artifact_digest: [1; 32],
            interface_digest: [1; 32],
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
            bindings: vec![0],
        }],
        fields,
        Vec::new(),
        vec![ComputeUniformLayout {
            name: "parameters".to_string(),
            binding: 0,
        }],
        Vec::new(),
        Vec::new(),
        16,
    )
    .unwrap();
    ComputeShaderPackage::new(shader, metadata).unwrap()
}

fn field(name: &str, offset: usize, size: usize) -> ComputeUniformField {
    ComputeUniformField {
        name: name.to_string(),
        offset,
        size,
    }
}

fn harness() -> (ScriptHarness, acacia_ecs::Entity) {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(ComputeShaderRegistry::new());
    harness.insert_resource(ComputeBufferRegistry::new());
    harness.insert_resource(ComputeDispatchQueue::new());
    let node = harness.spawn();
    (harness, node)
}

/// A shader over `package` registered without a shader module, as
/// `ComputeShader::new` registers one with its module.
fn registered(ctx: &mut ScriptCtx<'_>, package: ComputeShaderPackage) -> ComputeShader {
    let mut registry = ctx.resource_mut::<ComputeShaderRegistry>().unwrap();
    ComputeShader {
        handle: registry.register_package(package),
        dropped: registry.dropped_handles(),
    }
}

fn queued(ctx: &mut ScriptCtx<'_>) -> Vec<PendingDispatch> {
    ctx.resource_mut::<ComputeDispatchQueue>().unwrap().drain()
}

fn named(name: &str) -> String {
    name.to_string()
}

#[test]
fn kernels_and_inputs_are_asked_for_by_name_and_an_unknown_name_is_an_error() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let shader = registered(ctx, package(vec![field("scale", 0, 4)]));

        assert!(shader.kernel(ctx, "main").is_ok());
        assert!(shader.input(ctx, "scale").is_ok());
        assert_eq!(
            shader.kernel(ctx, "missing"),
            Err(ComputeShaderError::KernelNotFound { name: named("missing") })
        );
        assert_eq!(
            shader.input(ctx, "missing"),
            Err(ComputeShaderError::InputNotFound { name: named("missing") })
        );
    });
}

#[test]
fn handles_work_for_their_own_shader_alone() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let shader = registered(ctx, package(vec![field("scale", 0, 4)]));
        let other = registered(ctx, package(vec![field("scale", 0, 4)]));
        let kernel = other.kernel(ctx, "main").unwrap();
        let input = other.input(ctx, "scale").unwrap();

        assert_eq!(
            shader.dispatch(ctx, kernel, 1, 1, 1),
            Err(ComputeShaderError::ForeignKernel)
        );
        assert_eq!(shader.set_float(ctx, input, 1.0), Err(ComputeShaderError::ForeignInput));
        assert!(queued(ctx).is_empty());
    });
}

#[test]
fn value_setters_write_the_uniform_block_through_the_registry() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let scalars = registered(ctx, package(vec![field("scale", 0, 4), field("count", 4, 4)]));
        let vector = registered(ctx, package(vec![field("tint", 0, 16)]));
        let scale = scalars.input(ctx, "scale").unwrap();
        let count = scalars.input(ctx, "count").unwrap();
        let tint = vector.input(ctx, "tint").unwrap();

        assert_eq!(scalars.set_float(ctx, scale, 2.5), Ok(()));
        assert_eq!(scalars.set_int(ctx, count, -3), Ok(()));
        assert_eq!(vector.set_vector(ctx, tint, Vector4::new(1.0, 0.5, 0.25, 0.0)), Ok(()));

        let registry = ctx.resource::<ComputeShaderRegistry>().unwrap();
        let data = &registry.get(scalars.handle).unwrap().uniform_data;
        assert_eq!(data[..4], 2.5f32.to_le_bytes());
        assert_eq!(data[4..8], (-3i32).to_le_bytes());
        let data = &registry.get(vector.handle).unwrap().uniform_data;
        assert_eq!(data[4..8], 0.5f32.to_le_bytes());
        assert_eq!(data[8..12], 0.25f32.to_le_bytes());
    });
}

#[test]
fn value_setters_report_what_the_registry_refuses() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let shader = registered(ctx, package(vec![field("scale", 0, 4)]));
        let scale = shader.input(ctx, "scale").unwrap();

        assert_eq!(
            shader.set_float(ctx, scale, f32::NAN),
            Err(ComputeShaderError::NonFiniteValue { name: named("scale") })
        );
        assert!(matches!(
            shader.set_vector(ctx, scale, Vector4::ONE),
            Err(ComputeShaderError::InputTypeMismatch { name, .. }) if name == "scale"
        ));
        assert!(
            ctx.resource_mut::<ComputeShaderRegistry>()
                .unwrap()
                .destroy(shader.handle)
        );
        assert_eq!(
            shader.set_int(ctx, scale, 1),
            Err(ComputeShaderError::InvalidShaderHandle)
        );
    });
}

#[test]
fn dispatch_queues_checked_workgroup_counts_for_a_kernel() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let shader = registered(ctx, package(Vec::new()));
        let main = shader.kernel(ctx, "main").unwrap();

        assert_eq!(shader.dispatch(ctx, main, 4, 2, 1), Ok(()));
        let pending = queued(ctx);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].shader_handle, shader.handle);
        assert_eq!(pending[0].kernel, main);
        assert_eq!(pending[0].size, ComputeDispatchSize::Groups([4, 2, 1]));

        assert_eq!(
            shader.dispatch(ctx, main, 4, 0, 1),
            Err(ComputeShaderError::EmptyGroupCount)
        );
        assert!(queued(ctx).is_empty());
    });
}

#[test]
fn any_buffer_holds_the_counts_of_an_indirect_dispatch() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let shader = registered(ctx, package(Vec::new()));
        let main = shader.kernel(ctx, "main").unwrap();
        let args = ComputeBuffer::new(ctx, 6, 4).unwrap();

        assert_eq!(shader.dispatch_indirect(ctx, main, &args, 12), Ok(()));
        let pending = queued(ctx);
        assert_eq!(pending.len(), 1);
        assert_eq!(
            pending[0].size,
            ComputeDispatchSize::Indirect {
                buffer: args.handle(),
                offset: 12,
            }
        );

        assert_eq!(
            shader.dispatch_indirect(ctx, main, &args, 2),
            Err(ComputeShaderError::MisalignedIndirectOffset { offset: 2 })
        );
        assert_eq!(
            shader.dispatch_indirect(ctx, main, &args, 16),
            Err(ComputeShaderError::IndirectArgumentsOutOfRange { offset: 16, size: 24 })
        );
        assert!(
            ctx.resource_mut::<ComputeBufferRegistry>()
                .unwrap()
                .destroy(args.handle())
        );
        assert_eq!(
            shader.dispatch_indirect(ctx, main, &args, 0),
            Err(ComputeShaderError::InvalidIndirectBuffer)
        );
        assert!(queued(ctx).is_empty());
    });
}

#[test]
fn calls_report_a_world_without_compute_resources() {
    let (mut harness, node) = harness();
    let (shader, main, count) = harness.ctx(node, |ctx| {
        let shader = registered(ctx, package(vec![field("count", 0, 4)]));
        let main = shader.kernel(ctx, "main").unwrap();
        let count = shader.input(ctx, "count").unwrap();
        (shader, main, count)
    });
    let mut bare = ScriptHarness::new();
    let bare_node = bare.spawn();
    bare.ctx(bare_node, |ctx| {
        let missing = ComputeShaderError::MissingResource("ComputeShaderRegistry");
        assert_eq!(shader.kernel(ctx, "main"), Err(missing.clone()));
        assert_eq!(shader.input(ctx, "count"), Err(missing.clone()));
        assert_eq!(shader.set_int(ctx, count, 1), Err(missing.clone()));
        assert_eq!(shader.dispatch(ctx, main, 1, 1, 1), Err(missing));
        assert_eq!(
            ComputeShader::load(ctx, package(Vec::new())).err(),
            Some(ComputeShaderError::MissingResource("GpuDevice"))
        );
    });
}

#[test]
fn dropping_a_shader_hands_its_handle_to_the_registry_dropped_list() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let shader = registered(ctx, package(Vec::new()));
        let handle = shader.handle;
        let main = shader.kernel(ctx, "main").unwrap();
        assert_eq!(shader.dispatch(ctx, main, 1, 1, 1), Ok(()));

        drop(shader);

        let registry = ctx.resource::<ComputeShaderRegistry>().unwrap();
        assert_eq!(registry.dropped_handles().take(), vec![handle]);
        assert!(registry.get(handle).is_some());
        drop(registry);
        assert_eq!(queued(ctx).len(), 1);
    });
}

// ---- Declared-access scripts -----------------------------------------------

/// Finds the `main` kernel of the shader the test gives it, declaring
/// `ComputeShader` for reading.
#[script(access(call_read(ComputeShader)))]
#[derive(Clone, Default)]
struct KernelFinder {
    shader: Option<Arc<ComputeShader>>,
    kernel: Option<ComputeKernel>,
}

impl Update for KernelFinder {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.kernel = self.shader.as_ref().and_then(|shader| shader.kernel(cx, "main").ok());
    }
}

/// Queues a dispatch of the shader the test gives it, declaring
/// `ComputeShader` for reading alone.
#[script(access(call_read(ComputeShader)))]
#[derive(Clone, Default)]
struct ReadOnlyDispatcher {
    shader: Option<Arc<ComputeShader>>,
}

impl Update for ReadOnlyDispatcher {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if let Some(shader) = &self.shader {
            let main = shader.kernel(cx, "main").unwrap();
            let _ = shader.dispatch(cx, main, 1, 1, 1);
        }
    }
}

#[test]
fn a_script_declaring_compute_shader_for_reading_finds_its_kernels() {
    let (mut harness, node) = harness();
    harness.attach(node, KernelFinder::default());
    harness.script::<KernelFinder, _>(node, |finder, ctx| {
        finder.shader = Some(Arc::new(registered(ctx, package(Vec::new()))));
    });

    harness.update();

    assert!(
        harness
            .script::<KernelFinder, _>(node, |finder, _| finder.kernel)
            .is_some()
    );
}

#[test]
#[should_panic(expected = "`acacia_compute::ReadOnlyDispatcher::update` faulted in Update on ")]
fn a_dispatch_from_a_script_declaring_compute_shader_for_reading_faults() {
    let (mut harness, node) = harness();
    harness.attach(node, ReadOnlyDispatcher::default());
    harness.script::<ReadOnlyDispatcher, _>(node, |dispatcher, ctx| {
        dispatcher.shader = Some(Arc::new(registered(ctx, package(Vec::new()))));
    });

    harness.update();
}

/// A one-kernel `main` package with a storage buffer (`values`, binding 0),
/// sampled texture (`source`, binding 1) and `Rgba16Float` storage texture
/// (`target`, binding 2).
fn texture_package() -> ComputeShaderPackage {
    use acacia_gpu::{ComputeStorageBufferLayout, ComputeStorageTextureLayout, ComputeTextureLayout, TextureFormat};
    use acacia_rhi::TextureSampleClass;

    let shader = ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [2; 32],
            artifact_digest: [2; 32],
            interface_digest: [2; 32],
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
            bindings: vec![0, 1, 2],
        }],
        Vec::new(),
        vec![ComputeStorageBufferLayout {
            name: "values".to_string(),
            binding: 0,
            read_only: false,
        }],
        Vec::new(),
        vec![ComputeTextureLayout {
            name: "source".to_string(),
            binding: 1,
            sample_type: TextureSampleClass::Float,
        }],
        vec![ComputeStorageTextureLayout {
            name: "target".to_string(),
            binding: 2,
            format: TextureFormat::Rgba16Float,
        }],
        0,
    )
    .unwrap();
    ComputeShaderPackage::new(shader, metadata).unwrap()
}

#[test]
fn resource_setters_bind_and_report_each_error() {
    use acacia_core::AssetId;
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
    use acacia_gpu::{RuntimeRenderTextureRegistry, RuntimeTextureRegistry, TextureFormat};
    use acacia_rendering_script::{RenderTextureDescriptor, RuntimeTexture};

    let (mut harness, node) = harness();
    harness.insert_resource(RuntimeTextureRegistry::new());
    harness.insert_resource(RuntimeRenderTextureRegistry::new());

    harness.ctx(node, |ctx| {
        let shader = registered(ctx, texture_package());
        let main = shader.kernel(ctx, "main").unwrap();
        let values_input = shader.input(ctx, "values").unwrap();
        let source = shader.input(ctx, "source").unwrap();
        let target = shader.input(ctx, "target").unwrap();
        let values = ComputeBuffer::new(ctx, 4, 4).unwrap();
        let args = ComputeBuffer::new(ctx, 3, 4).unwrap();
        let runtime_tex = RuntimeTexture::new(ctx, 4, 4, TextureFormat::Rgba8Unorm).unwrap();
        let matching_rt = RuntimeRenderTexture::new(ctx, RenderTextureDescriptor::hdr(4, 4)).unwrap();
        let wrong_format_rt = RuntimeRenderTexture::new(ctx, RenderTextureDescriptor::ldr(4, 4)).unwrap();
        let asset_ref = texture_ref_from_parts(TextureRefParts::Texture(AssetId::new()));
        let render_asset_ref = texture_ref_from_parts(TextureRefParts::RenderTexture(AssetId::new()));
        let not_set = |name| Err(ComputeShaderError::InputNotSet { name: named(name) });

        // An unset input refuses dispatches when they are queued.
        assert_eq!(shader.dispatch(ctx, main, 1, 1, 1), not_set("values"));
        assert_eq!(shader.dispatch_indirect(ctx, main, &args, 0), not_set("values"));
        assert_eq!(shader.set_buffer(ctx, values_input, &values), Ok(()));

        assert_eq!(shader.dispatch(ctx, main, 1, 1, 1), not_set("source"));
        for texture in [
            TextureRef::from(&runtime_tex),
            TextureRef::from(&wrong_format_rt),
            asset_ref,
            render_asset_ref,
        ] {
            assert_eq!(shader.set_texture(ctx, source, texture), Ok(()));
        }

        assert_eq!(shader.dispatch(ctx, main, 1, 1, 1), not_set("target"));
        assert_eq!(shader.set_storage_texture(ctx, target, &matching_rt), Ok(()));
        assert_eq!(shader.dispatch(ctx, main, 1, 1, 1), Ok(()));
        assert_eq!(shader.dispatch_indirect(ctx, main, &args, 0), Ok(()));

        assert!(matches!(
            shader.set_texture(ctx, target, TextureRef::from(&runtime_tex)),
            Err(ComputeShaderError::InputTypeMismatch { name, .. }) if name == "target"
        ));
        assert!(matches!(
            shader.set_buffer(ctx, source, &values),
            Err(ComputeShaderError::InputTypeMismatch { name, .. }) if name == "source"
        ));
        assert!(matches!(
            shader.set_storage_texture(ctx, source, &matching_rt),
            Err(ComputeShaderError::InputTypeMismatch { name, .. }) if name == "source"
        ));
        assert_eq!(
            shader.set_texture(ctx, source, TextureRef::nil()),
            Err(ComputeShaderError::NilTexture { name: named("source") })
        );
        assert_eq!(
            shader.set_storage_texture(ctx, target, &wrong_format_rt),
            Err(ComputeShaderError::StorageFormatMismatch {
                name: named("target"),
                expected: TextureFormat::Rgba16Float,
                found: TextureFormat::Rgba8UnormSrgb,
            })
        );
        assert!(
            ctx.resource_mut::<ComputeBufferRegistry>()
                .unwrap()
                .destroy(args.handle())
        );
        assert_eq!(
            shader.set_buffer(ctx, values_input, &args),
            Err(ComputeShaderError::InvalidBuffer { name: named("values") })
        );

        // Refused calls leave the earlier bindings intact.
        {
            let registry = ctx.resource::<ComputeShaderRegistry>().unwrap();
            let entry = registry.get(shader.handle).unwrap();
            assert_eq!(entry.buffer_bindings.get("values"), Some(&values.handle().value()));
            assert_eq!(entry.texture_bindings.get("source").unwrap().texture, render_asset_ref);
            assert_eq!(
                entry.storage_texture_bindings.get("target"),
                Some(&runtime_render_texture_handle(&matching_rt).value())
            );
        }

        assert!(
            ctx.resource_mut::<ComputeShaderRegistry>()
                .unwrap()
                .destroy(shader.handle)
        );
        assert_eq!(
            shader.set_texture(ctx, source, TextureRef::from(&runtime_tex)),
            Err(ComputeShaderError::InvalidShaderHandle)
        );
        assert_eq!(
            shader.set_storage_texture(ctx, target, &matching_rt),
            Err(ComputeShaderError::InvalidShaderHandle)
        );
    });
}

/// The errors of the registries reach a script as the same error with the same
/// message.
#[test]
fn registry_errors_keep_their_message() {
    use acacia_gpu::TextureFormat;
    use acacia_gpu::compute_buffer::ComputeDataError;
    use acacia_gpu::compute_shader::{ComputeInputError as Input, ComputeQueueError as Queue};

    use crate::ComputeBufferError;

    let name = || named("values");
    let inputs = [
        Input::InvalidShaderHandle,
        Input::InputNotFound { name: name() },
        Input::ForeignInput,
        Input::InputTypeMismatch {
            name: name(),
            expected: "a storage buffer",
        },
        Input::NonFiniteValue { name: name() },
        Input::InvalidBuffer { name: name() },
        Input::NilTexture { name: name() },
        Input::StorageFormatMismatch {
            name: name(),
            expected: TextureFormat::Rgba16Float,
            found: TextureFormat::Rgba8Unorm,
        },
        Input::MultisampledStorageTexture { name: name() },
        Input::InvalidRenderTexture { name: name() },
    ];
    for error in inputs {
        let message = error.to_string();
        assert_eq!(ComputeShaderError::from(error).to_string(), message);
    }
    let queue = [
        Queue::InvalidShaderHandle,
        Queue::KernelNotFound { name: name() },
        Queue::ForeignKernel,
        Queue::EmptyGroupCount,
        Queue::InputNotSet { name: name() },
        Queue::InvalidIndirectBuffer,
        Queue::MisalignedIndirectOffset { offset: 2 },
        Queue::IndirectArgumentsOutOfRange { offset: 4, size: 12 },
    ];
    for error in queue {
        let message = error.to_string();
        assert_eq!(ComputeShaderError::from(error).to_string(), message);
    }
    for error in [
        ComputeDataError::InvalidBufferHandle,
        ComputeDataError::DataLengthMismatch { expected: 4, found: 3 },
    ] {
        let message = error.to_string();
        assert_eq!(ComputeBufferError::from(error).to_string(), message);
    }
}
