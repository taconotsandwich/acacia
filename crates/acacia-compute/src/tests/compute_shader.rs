use std::sync::Arc;

use acacia_gpu::api::{ShaderArtifactPackage, ShaderEntryPoint};
use acacia_gpu::{
    ComputeBufferType, ComputeKernelDescriptor, ComputeShaderMetadata, ComputeUniformField, ComputeUniformLayout,
};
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

#[test]
fn find_kernel_names_the_kernels_of_the_package() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let shader = registered(ctx, package(Vec::new()));

        assert_eq!(shader.find_kernel(ctx, "main"), Some(0));
        assert_eq!(shader.find_kernel(ctx, "missing"), None);
    });
}

#[test]
fn parameter_setters_write_the_uniform_block_through_the_registry() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let scalars = registered(ctx, package(vec![field("scale", 0, 4), field("count", 4, 4)]));
        let vector = registered(ctx, package(vec![field("tint", 0, 16)]));

        assert_eq!(scalars.set_float(ctx, "scale", 2.5), Ok(()));
        assert_eq!(scalars.set_int(ctx, "count", -3), Ok(()));
        assert_eq!(
            vector.set_vector(ctx, "tint", Vector4::new(1.0, 0.5, 0.25, 0.0)),
            Ok(())
        );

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
fn parameter_setters_report_what_the_registry_refuses() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let shader = registered(ctx, package(vec![field("scale", 0, 4)]));

        assert_eq!(
            shader.set_float(ctx, "scale", f32::NAN),
            Err(ComputeShaderError::NonFiniteValue)
        );
        assert_eq!(
            shader.set_vector(ctx, "scale", Vector4::ONE),
            Err(ComputeShaderError::ParameterNotFound("scale".to_string()))
        );
        assert_eq!(
            shader.set_int(ctx, "missing", 1),
            Err(ComputeShaderError::ParameterNotFound("missing".to_string()))
        );
        assert!(
            ctx.resource_mut::<ComputeShaderRegistry>()
                .unwrap()
                .destroy(shader.handle)
        );
        assert_eq!(
            shader.set_int(ctx, "scale", 1),
            Err(ComputeShaderError::InvalidShaderHandle)
        );
    });
}

#[test]
fn set_buffer_records_the_buffer_binding() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let shader = registered(ctx, package(Vec::new()));
        let buffer = ComputeBuffer::new(ctx, 4, 4, ComputeBufferType::Default).unwrap();

        assert_eq!(shader.set_buffer(ctx, "values", &buffer), Ok(()));

        let registry = ctx.resource::<ComputeShaderRegistry>().unwrap();
        let bindings = &registry.get(shader.handle).unwrap().buffer_bindings;
        assert_eq!(bindings.get("values"), Some(&buffer.handle().value()));
    });
}

#[test]
fn dispatch_queues_checked_workgroup_counts_for_a_known_kernel() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let shader = registered(ctx, package(Vec::new()));

        assert_eq!(shader.dispatch(ctx, 0, 4, 2, 1), Ok(()));
        let pending = queued(ctx);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].shader_handle, shader.handle);
        assert_eq!(pending[0].kernel_index, 0);
        assert_eq!(pending[0].size, ComputeDispatchSize::Groups([4, 2, 1]));

        assert_eq!(
            shader.dispatch(ctx, 0, 4, 0, 1),
            Err(ComputeShaderError::Dispatch(
                "dispatch workgroup counts must be positive".to_string()
            ))
        );
        assert_eq!(
            shader.dispatch(ctx, 1, 1, 1, 1),
            Err(ComputeShaderError::Dispatch("invalid compute kernel index".to_string()))
        );
        assert!(queued(ctx).is_empty());
    });
}

#[test]
fn dispatch_indirect_queues_only_counts_an_indirect_arguments_buffer_holds() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let shader = registered(ctx, package(Vec::new()));
        let args = ComputeBuffer::new(ctx, 6, 4, ComputeBufferType::IndirectArguments).unwrap();
        let plain = ComputeBuffer::new(ctx, 6, 4, ComputeBufferType::Default).unwrap();

        assert_eq!(shader.dispatch_indirect(ctx, 0, &args, 12), Ok(()));
        let pending = queued(ctx);
        assert_eq!(pending.len(), 1);
        assert_eq!(
            pending[0].size,
            ComputeDispatchSize::Indirect {
                buffer: args.handle(),
                offset: 12,
            }
        );

        for (buffer, offset) in [(&plain, 0), (&args, 2), (&args, 16)] {
            assert!(matches!(
                shader.dispatch_indirect(ctx, 0, buffer, offset),
                Err(ComputeShaderError::Dispatch(_))
            ));
        }
        assert!(matches!(
            shader.dispatch_indirect(ctx, 1, &args, 0),
            Err(ComputeShaderError::Dispatch(_))
        ));
        assert!(queued(ctx).is_empty());
    });
}

#[test]
fn calls_report_a_world_without_compute_resources() {
    let (mut harness, node) = harness();
    let shader = harness.ctx(node, |ctx| registered(ctx, package(Vec::new())));
    let mut bare = ScriptHarness::new();
    let bare_node = bare.spawn();
    bare.ctx(bare_node, |ctx| {
        let missing = Err(ComputeShaderError::MissingResource("ComputeShaderRegistry"));
        assert_eq!(shader.find_kernel(ctx, "main"), None);
        assert_eq!(shader.set_int(ctx, "count", 1), missing);
        assert_eq!(shader.dispatch(ctx, 0, 1, 1, 1), missing);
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
        assert_eq!(shader.dispatch(ctx, 0, 1, 1, 1), Ok(()));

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
    kernel: Option<usize>,
}

impl Update for KernelFinder {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.kernel = self.shader.as_ref().and_then(|shader| shader.find_kernel(cx, "main"));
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
            let _ = shader.dispatch(cx, 0, 1, 1, 1);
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

    assert_eq!(
        harness.script::<KernelFinder, _>(node, |finder, _| finder.kernel),
        Some(0)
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
fn set_texture_and_set_storage_texture_bind_and_report_each_error() {
    use acacia_core::AssetId;
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
    use acacia_gpu::{ComputeBindingError, RuntimeRenderTextureRegistry, RuntimeTextureRegistry, TextureFormat};
    use acacia_rendering_script::{RenderTextureDescriptor, RuntimeTexture};

    let (mut harness, node) = harness();
    harness.insert_resource(RuntimeTextureRegistry::new());
    harness.insert_resource(RuntimeRenderTextureRegistry::new());

    harness.ctx(node, |ctx| {
        let shader = registered(ctx, texture_package());
        let values = ComputeBuffer::new(ctx, 4, 4, ComputeBufferType::Default).unwrap();
        let args = ComputeBuffer::new(ctx, 3, 4, ComputeBufferType::IndirectArguments).unwrap();
        let runtime_tex = RuntimeTexture::new(ctx, 4, 4, TextureFormat::Rgba8Unorm).unwrap();
        let matching_rt = RuntimeRenderTexture::new(ctx, RenderTextureDescriptor::hdr(4, 4)).unwrap();
        let wrong_format_rt = RuntimeRenderTexture::new(ctx, RenderTextureDescriptor::ldr(4, 4)).unwrap();
        let asset_ref = texture_ref_from_parts(TextureRefParts::Texture(AssetId::new()));
        let render_asset_ref = texture_ref_from_parts(TextureRefParts::RenderTexture(AssetId::new()));

        // Rule 3: missing buffer, sampled texture and storage texture refuse dispatches at queue time.
        assert_eq!(
            shader.dispatch(ctx, 0, 1, 1, 1),
            Err(ComputeShaderError::Dispatch(
                "missing compute buffer binding 'values'".to_string()
            ))
        );
        assert_eq!(
            shader.dispatch_indirect(ctx, 0, &args, 0),
            Err(ComputeShaderError::Dispatch(
                "missing compute buffer binding 'values'".to_string()
            ))
        );
        assert_eq!(shader.set_buffer(ctx, "values", &values), Ok(()));

        assert_eq!(
            shader.dispatch(ctx, 0, 1, 1, 1),
            Err(ComputeShaderError::Dispatch(
                "missing texture binding 'source'".to_string()
            ))
        );
        assert_eq!(
            shader.set_texture(ctx, "source", TextureRef::from(&runtime_tex)),
            Ok(())
        );
        assert_eq!(
            shader.set_texture(ctx, "source", TextureRef::from(&wrong_format_rt)),
            Ok(())
        );
        assert_eq!(shader.set_texture(ctx, "source", asset_ref), Ok(()));
        assert_eq!(shader.set_texture(ctx, "source", render_asset_ref), Ok(()));

        assert_eq!(
            shader.dispatch(ctx, 0, 1, 1, 1),
            Err(ComputeShaderError::Dispatch(
                "missing storage texture binding 'target'".to_string()
            ))
        );
        assert_eq!(shader.set_storage_texture(ctx, "target", &matching_rt), Ok(()));
        assert_eq!(shader.dispatch(ctx, 0, 1, 1, 1), Ok(()));
        assert_eq!(shader.dispatch_indirect(ctx, 0, &args, 0), Ok(()));

        // Rule 2 refusals and their ComputeShaderError variants.
        assert_eq!(
            shader.set_texture(ctx, "target", TextureRef::from(&runtime_tex)),
            Err(ComputeShaderError::NotATextureBinding("target".to_string()))
        );
        assert_eq!(
            shader.set_texture(ctx, "source", TextureRef::nil()),
            Err(ComputeShaderError::NilTexture("source".to_string()))
        );
        assert_eq!(
            shader.set_storage_texture(ctx, "source", &matching_rt),
            Err(ComputeShaderError::NotAStorageTextureBinding("source".to_string()))
        );
        assert_eq!(
            shader.set_storage_texture(ctx, "target", &wrong_format_rt),
            Err(ComputeShaderError::StorageFormatMismatch {
                name: "target".to_string(),
                expected: TextureFormat::Rgba16Float,
                found: TextureFormat::Rgba8UnormSrgb,
            })
        );
        assert_eq!(
            ComputeShaderError::from(ComputeBindingError::MultisampledStorageTexture {
                name: "target".to_string(),
            }),
            ComputeShaderError::MultisampledStorageTexture("target".to_string())
        );

        // Refused calls leave the prior bindings intact.
        {
            let registry = ctx.resource::<ComputeShaderRegistry>().unwrap();
            let entry = registry.get(shader.handle).unwrap();
            assert_eq!(entry.texture_bindings.get("source").unwrap().texture, render_asset_ref);
            assert_eq!(
                entry.storage_texture_bindings.get("target"),
                Some(&runtime_render_texture_handle(&matching_rt).value())
            );
        }

        // Dead shader handle is refused by both setters.
        assert!(
            ctx.resource_mut::<ComputeShaderRegistry>()
                .unwrap()
                .destroy(shader.handle)
        );
        assert_eq!(
            shader.set_texture(ctx, "source", TextureRef::from(&runtime_tex)),
            Err(ComputeShaderError::InvalidShaderHandle)
        );
        assert_eq!(
            shader.set_storage_texture(ctx, "target", &matching_rt),
            Err(ComputeShaderError::InvalidShaderHandle)
        );
    });
}
