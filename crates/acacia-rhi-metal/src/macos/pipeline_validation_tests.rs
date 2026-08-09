use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendFactor, BufferBindingType,
    ColorTargetState, ColorWrites, Fact, FragmentState, GraphicsCapabilities, GraphicsFeatures,
    GraphicsLimits, IndexFormat, PrimitiveTopology, RenderPipelineDescriptor, RhiError,
    SamplerBindingType, ShaderEntryPointId, ShaderHandle, ShaderStage, ShaderStages,
    StorageTextureAccess, TextureFormat, TextureFormatCapabilities, TextureFormatFeatures,
    TextureSampleType, TextureUsages, TextureViewDimension, VertexAttribute, VertexBufferLayout,
    VertexFormat, VertexState, VertexStepMode,
};

use super::*;
use crate::MetalEntryPointAbi;

fn capabilities() -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits::default(),
        formats: Vec::new(),
        timestamp_period_picoseconds: Fact::unavailable(),
    }
}

fn layout(entries: Vec<BindGroupLayoutEntry>) -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: None,
        entries,
    }
}

fn entry(ty: BindingType, count: Option<u32>) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding: 0,
        visibility: ShaderStages::COMPUTE,
        ty,
        count,
    }
}

fn uniform(dynamic: bool) -> BindingType {
    BindingType::Buffer {
        ty: BufferBindingType::Uniform,
        has_dynamic_offset: dynamic,
        min_binding_size: None,
    }
}

fn storage(dynamic: bool) -> BindingType {
    BindingType::Buffer {
        ty: BufferBindingType::Storage { read_only: false },
        has_dynamic_offset: dynamic,
        min_binding_size: None,
    }
}

fn assert_limit(error: RhiError, name: &'static str, required: u64, supported: u64) {
    match error {
        RhiError::LimitExceeded {
            name: actual_name,
            required: actual_required,
            supported: actual_supported,
        } => {
            assert_eq!(actual_name, name);
            assert_eq!(actual_required, required);
            assert_eq!(actual_supported, supported);
        }
        other => panic!("expected {name} LimitExceeded, got {other:?}"),
    }
}

fn assert_invalid(error: RhiError, reason: &str) {
    match error {
        RhiError::InvalidDescriptor {
            object: "render pipeline",
            reason: actual,
        } => assert_eq!(actual, reason),
        other => panic!("expected render-pipeline InvalidDescriptor, got {other:?}"),
    }
}

fn render_descriptor() -> RenderPipelineDescriptor {
    RenderPipelineDescriptor {
        label: None,
        bind_group_layouts: Vec::new(),
        immediate_data_size: 0,
        vertex: VertexState {
            shader: ShaderHandle::PLACEHOLDER,
            entry_point: ShaderEntryPointId::new(1, 1).expect("nonzero entry point"),
            buffers: Vec::new(),
            constants: Vec::new(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: None,
        multiview_mask: None,
    }
}

fn vertex_buffer(array_stride: u64, attributes: Vec<VertexAttribute>) -> VertexBufferLayout {
    VertexBufferLayout {
        array_stride,
        step_mode: VertexStepMode::Vertex,
        attributes,
    }
}

fn advertise_color(capabilities: &mut GraphicsCapabilities, format: TextureFormat) {
    capabilities.formats.push(TextureFormatCapabilities {
        format,
        allowed_usages: TextureUsages::RENDER_ATTACHMENT,
        features: TextureFormatFeatures::empty(),
    });
}

fn color_target(format: TextureFormat) -> FragmentState {
    FragmentState {
        shader: ShaderHandle::PLACEHOLDER,
        entry_point: ShaderEntryPointId::new(1, 2).expect("nonzero entry point"),
        targets: vec![Some(ColorTargetState {
            format,
            blend: None,
            write_mask: ColorWrites::ALL,
        })],
        constants: Vec::new(),
    }
}

#[test]
fn maximum_bind_group_count_uses_the_typed_limit() {
    // Old wgpu: LimitExceeded(max_bind_groups); old Metal: InvalidDescriptor("bind group layout count exceeds the adapter limit").
    let mut capabilities = capabilities();
    capabilities.limits.max_bind_groups = 0;
    let layout = layout(Vec::new());
    let error = validate_pipeline_layouts("pipeline", &[&layout], &capabilities).unwrap_err();
    assert_limit(error, "max_bind_groups", 1, 0);
}

#[test]
fn dynamic_uniform_pipeline_buffer_count_uses_typed_limit() {
    // Old wgpu: LimitExceeded(max_dynamic_uniform_buffers_per_pipeline_layout); old Metal: one
    // generic InvalidDescriptor for either dynamic-buffer count.
    let mut capabilities = capabilities();
    capabilities
        .limits
        .max_dynamic_uniform_buffers_per_pipeline_layout = 0;
    let uniform_layout = layout(vec![entry(uniform(true), None)]);
    let error =
        validate_pipeline_layouts("pipeline", &[&uniform_layout], &capabilities).unwrap_err();
    assert_limit(
        error,
        "max_dynamic_uniform_buffers_per_pipeline_layout",
        1,
        0,
    );
}

#[test]
fn dynamic_storage_pipeline_buffer_count_uses_typed_limit() {
    // Old wgpu: LimitExceeded(max_dynamic_storage_buffers_per_pipeline_layout); old Metal: one
    // generic InvalidDescriptor for either dynamic-buffer count.
    let mut capabilities = capabilities();
    capabilities
        .limits
        .max_dynamic_storage_buffers_per_pipeline_layout = 0;
    let storage_layout = layout(vec![entry(storage(true), None)]);
    let error =
        validate_pipeline_layouts("pipeline", &[&storage_layout], &capabilities).unwrap_err();
    assert_limit(
        error,
        "max_dynamic_storage_buffers_per_pipeline_layout",
        1,
        0,
    );
}

#[test]
fn non_sampler_pipeline_limit_is_portable_and_typed() {
    // Old wgpu: InvalidDescriptor("pipeline exceeds max_non_sampler_bindings"); old Metal: accepted the excess binding.
    let mut capabilities = capabilities();
    capabilities.limits.max_non_sampler_bindings = 0;
    let layout = layout(vec![entry(uniform(false), None)]);
    let error = validate_pipeline_layouts("pipeline", &[&layout], &capabilities).unwrap_err();
    assert_limit(error, "max_non_sampler_bindings", 1, 0);
}

fn assert_stage_limit(
    name: &'static str,
    entry: BindGroupLayoutEntry,
    configure: impl FnOnce(&mut GraphicsLimits),
) {
    let mut capabilities = capabilities();
    configure(&mut capabilities.limits);
    let layout = layout(vec![entry]);
    let error = validate_pipeline_layouts("pipeline", &[&layout], &capabilities).unwrap_err();
    assert_limit(error, name, 1, 0);
}

#[test]
fn sampled_texture_per_stage_limit_is_portable_and_typed() {
    // Old wgpu: LimitExceeded(max_sampled_textures_per_shader_stage); old Metal: accepted the
    // aggregate per-stage excess.
    assert_stage_limit(
        "max_sampled_textures_per_shader_stage",
        entry(
            BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: true },
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            None,
        ),
        |limits| limits.max_sampled_textures_per_shader_stage = 0,
    );
}

#[test]
fn sampler_per_stage_limit_is_portable_and_typed() {
    // Old wgpu: LimitExceeded(max_samplers_per_shader_stage); old Metal: accepted the aggregate
    // per-stage excess.
    assert_stage_limit(
        "max_samplers_per_shader_stage",
        entry(BindingType::Sampler(SamplerBindingType::Filtering), None),
        |limits| limits.max_samplers_per_shader_stage = 0,
    );
}

#[test]
fn storage_buffer_per_stage_limit_is_portable_and_typed() {
    // Old wgpu: LimitExceeded(max_storage_buffers_per_shader_stage); old Metal: accepted the
    // aggregate per-stage excess.
    assert_stage_limit(
        "max_storage_buffers_per_shader_stage",
        entry(storage(false), None),
        |limits| limits.max_storage_buffers_per_shader_stage = 0,
    );
}

#[test]
fn storage_texture_per_stage_limit_is_portable_and_typed() {
    // Old wgpu: LimitExceeded(max_storage_textures_per_shader_stage); old Metal: accepted the
    // aggregate per-stage excess.
    assert_stage_limit(
        "max_storage_textures_per_shader_stage",
        entry(
            BindingType::StorageTexture {
                access: StorageTextureAccess::WriteOnly,
                format: TextureFormat::Rgba8Unorm,
                view_dimension: TextureViewDimension::D2,
            },
            None,
        ),
        |limits| limits.max_storage_textures_per_shader_stage = 0,
    );
}

#[test]
fn uniform_buffer_per_stage_limit_is_portable_and_typed() {
    // Old wgpu: LimitExceeded(max_uniform_buffers_per_shader_stage); old Metal: accepted the
    // aggregate per-stage excess.
    assert_stage_limit(
        "max_uniform_buffers_per_shader_stage",
        entry(uniform(false), None),
        |limits| limits.max_uniform_buffers_per_shader_stage = 0,
    );
}

#[test]
fn binding_array_element_per_stage_limit_is_portable_and_typed() {
    // Old wgpu: LimitExceeded(max_binding_array_elements_per_shader_stage); old Metal: accepted
    // the aggregate per-stage excess.
    assert_stage_limit(
        "max_binding_array_elements_per_shader_stage",
        entry(
            BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: true },
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            Some(1),
        ),
        |limits| limits.max_binding_array_elements_per_shader_stage = 0,
    );
}

#[test]
fn sampler_array_element_per_stage_limit_is_portable_and_typed() {
    // Old wgpu: LimitExceeded(max_binding_array_sampler_elements_per_shader_stage); old Metal:
    // accepted the aggregate per-stage excess.
    assert_stage_limit(
        "max_binding_array_sampler_elements_per_shader_stage",
        entry(BindingType::Sampler(SamplerBindingType::Filtering), Some(1)),
        |limits| {
            limits.max_binding_array_elements_per_shader_stage = 1;
            limits.max_binding_array_sampler_elements_per_shader_stage = 0;
        },
    );
}

#[test]
fn workgroup_axis_limit_is_typed() {
    // Old wgpu: InvalidDescriptor("shader workgroup dimension exceeds the device limit"); old Metal: aggregate InvalidDescriptor for size or memory.
    let mut capabilities = capabilities();
    capabilities.limits.max_compute_workgroup_size = [1; 3];
    let error = validate_compute_workgroup([2, 1, 1], 0, &capabilities).unwrap_err();
    assert_limit(error, "max_compute_workgroup_size", 2, 1);
}

#[test]
fn workgroup_invocation_limit_is_typed() {
    // Old wgpu: LimitExceeded(max_compute_invocations_per_workgroup); old Metal: aggregate InvalidDescriptor for size or memory.
    let mut capabilities = capabilities();
    capabilities.limits.max_compute_invocations_per_workgroup = 1;
    let error = validate_compute_workgroup([2, 1, 1], 0, &capabilities).unwrap_err();
    assert_limit(error, "max_compute_invocations_per_workgroup", 2, 1);
}

#[test]
fn workgroup_storage_limit_is_portable_and_typed() {
    // Old wgpu: omitted the storage check; old Metal: aggregate InvalidDescriptor for size or memory.
    let mut capabilities = capabilities();
    capabilities.limits.max_compute_workgroup_storage_size = 4;
    let error = validate_compute_workgroup([1; 3], 8, &capabilities).unwrap_err();
    assert_limit(error, "max_compute_workgroup_storage_size", 8, 4);
}

#[test]
fn vertex_buffer_count_limit_is_typed() {
    // Old wgpu: LimitExceeded(max_vertex_buffers); old Metal: aggregate InvalidDescriptor for vertex buffers, samples, or mask.
    let mut capabilities = capabilities();
    capabilities.limits.max_vertex_buffers = 0;
    let mut descriptor = render_descriptor();
    descriptor.vertex.buffers.push(vertex_buffer(4, Vec::new()));
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_limit(error, "max_vertex_buffers", 1, 0);
}

#[test]
fn vertex_attribute_count_limit_is_typed() {
    // Old wgpu: LimitExceeded(max_vertex_attributes); old Metal: aggregate InvalidDescriptor for attribute count, stride, or offset.
    let mut capabilities = capabilities();
    capabilities.limits.max_vertex_attributes = 0;
    let mut descriptor = render_descriptor();
    descriptor.vertex.buffers.push(vertex_buffer(
        4,
        vec![VertexAttribute {
            format: VertexFormat::Float32,
            offset: 0,
            shader_location: 0,
        }],
    ));
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_limit(error, "max_vertex_attributes", 1, 0);
}

#[test]
fn vertex_stride_limit_is_typed() {
    // Old wgpu: aggregate InvalidDescriptor for zero, alignment, or limit; old Metal: aggregate InvalidDescriptor for attribute count, stride, or offset.
    let mut capabilities = capabilities();
    capabilities.limits.max_vertex_buffer_array_stride = 4;
    let mut descriptor = render_descriptor();
    descriptor.vertex.buffers.push(vertex_buffer(8, Vec::new()));
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_limit(error, "max_vertex_buffer_array_stride", 8, 4);
}

#[test]
fn zero_vertex_stride_is_rejected_even_without_attributes() {
    // Old wgpu: InvalidDescriptor; old Metal: accepted zero stride when the layout had no attributes.
    let capabilities = capabilities();
    let mut descriptor = render_descriptor();
    descriptor.vertex.buffers.push(vertex_buffer(0, Vec::new()));
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_invalid(
        error,
        "vertex buffer stride is zero, unaligned, or exceeds the device limit",
    );
}

#[test]
fn vertex_stride_requires_four_byte_alignment() {
    // Old wgpu: InvalidDescriptor; old Metal: accepted a non-four-byte-aligned stride.
    let capabilities = capabilities();
    let mut descriptor = render_descriptor();
    descriptor.vertex.buffers.push(vertex_buffer(6, Vec::new()));
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_invalid(
        error,
        "vertex buffer stride is zero, unaligned, or exceeds the device limit",
    );
}

#[test]
fn vertex_attribute_offset_requires_portable_alignment() {
    // Old wgpu: InvalidDescriptor; old Metal: accepted an offset not aligned to min(format size, 4).
    let capabilities = capabilities();
    let mut descriptor = render_descriptor();
    descriptor.vertex.buffers.push(vertex_buffer(
        8,
        vec![VertexAttribute {
            format: VertexFormat::Float32,
            offset: 2,
            shader_location: 0,
        }],
    ));
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_invalid(
        error,
        "vertex attribute location, alignment, or extent is invalid",
    );
}

#[test]
fn vertex_attribute_count_overflow_is_rejected() {
    // Old wgpu: InvalidDescriptor("vertex attribute count overflows"); old Metal: unchecked usize summation.
    let error = add_attribute_count(usize::MAX, 1).unwrap_err();
    assert_invalid(error, "vertex attribute count overflows");
}

#[test]
fn strip_index_format_presence_matches_strip_topology() {
    // Old wgpu: required the format exactly for strips; old Metal: accepted a strip topology with no format.
    let capabilities = capabilities();
    let mut descriptor = render_descriptor();
    descriptor.primitive.topology = PrimitiveTopology::TriangleStrip;
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_invalid(
        error,
        "strip index format must be present exactly for strip topologies",
    );
    descriptor.primitive.strip_index_format = Some(IndexFormat::Uint16);
    assert!(validate_render_pipeline(&descriptor, &capabilities).is_ok());
}

#[test]
fn unclipped_depth_requires_the_graphics_feature() {
    // Old wgpu: RequiredFeatureMissing(DEPTH_CLIP_CONTROL); old Metal: accepted without checking the advertised feature.
    let capabilities = capabilities();
    let mut descriptor = render_descriptor();
    descriptor.primitive.unclipped_depth = true;
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert!(matches!(
        error,
        RhiError::RequiredFeatureMissing {
            feature: "DEPTH_CLIP_CONTROL"
        }
    ));
}

#[test]
fn depth_format_cannot_be_a_color_target() {
    // Old wgpu: InvalidDescriptor("color target format is not renderable as color"); old Metal: accepted an advertised depth render attachment as color.
    let mut capabilities = capabilities();
    advertise_color(&mut capabilities, TextureFormat::Depth32Float);
    let mut descriptor = render_descriptor();
    descriptor.fragment = Some(color_target(TextureFormat::Depth32Float));
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_invalid(error, "color target format is not renderable as color");
}

#[test]
fn color_target_count_limit_is_typed() {
    // Old wgpu: LimitExceeded(max_color_attachments); old Metal: InvalidDescriptor("color target count exceeds the adapter limit").
    let mut capabilities = capabilities();
    capabilities.limits.max_color_attachments = 0;
    let mut descriptor = render_descriptor();
    descriptor.fragment = Some(FragmentState {
        shader: ShaderHandle::PLACEHOLDER,
        entry_point: ShaderEntryPointId::new(1, 2).expect("nonzero entry point"),
        targets: vec![None],
        constants: Vec::new(),
    });
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_limit(error, "max_color_attachments", 1, 0);
}

#[test]
fn color_attachment_byte_limit_is_typed() {
    // Old wgpu: LimitExceeded(max_color_attachment_bytes_per_sample); old Metal: InvalidDescriptor("color attachment bytes per sample exceed the adapter limit").
    let mut capabilities = capabilities();
    capabilities.limits.max_color_attachment_bytes_per_sample = 15;
    advertise_color(&mut capabilities, TextureFormat::Rgba32Float);
    let mut descriptor = render_descriptor();
    descriptor.fragment = Some(color_target(TextureFormat::Rgba32Float));
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_limit(error, "max_color_attachment_bytes_per_sample", 16, 15);
}

#[test]
fn color_attachment_byte_cost_overflow_is_rejected() {
    // Old wgpu: InvalidDescriptor("color attachment byte cost overflows"); old Metal: unchecked u32 addition.
    let error = add_color_attachment_bytes(u32::MAX, TextureFormat::R8Unorm).unwrap_err();
    assert_invalid(error, "color attachment byte cost overflows");
}

#[test]
fn zero_multiview_mask_uses_descriptor_error() {
    // Old wgpu: InvalidDescriptor for a zero mask; old Metal: Unsupported for every Some(mask).
    assert_invalid(
        validate_multiview(Some(0), &capabilities()).unwrap_err(),
        "multiview mask is zero",
    );
}

#[test]
fn multiview_requires_the_graphics_feature() {
    // Old wgpu: RequiredFeatureMissing(MULTIVIEW); old Metal: Unsupported for every Some(mask).
    assert!(matches!(
        validate_multiview(Some(1), &capabilities()).unwrap_err(),
        RhiError::RequiredFeatureMissing {
            feature: "MULTIVIEW"
        }
    ));
}

#[test]
fn multiview_count_uses_typed_limit() {
    // Old wgpu: LimitExceeded(max_multiview_view_count); old Metal: Unsupported for every
    // Some(mask).
    let mut capabilities = capabilities();
    capabilities.features |= GraphicsFeatures::MULTIVIEW;
    capabilities.limits.max_multiview_view_count = 1;
    assert_limit(
        validate_multiview(Some(3), &capabilities).unwrap_err(),
        "max_multiview_view_count",
        2,
        1,
    );
}

#[test]
fn sparse_multiview_mask_uses_descriptor_error() {
    // Old wgpu: InvalidDescriptor for a sparse mask; old Metal: Unsupported for every Some(mask).
    let mut capabilities = capabilities();
    capabilities.features |= GraphicsFeatures::MULTIVIEW;
    capabilities.limits.max_multiview_view_count = 3;
    assert_invalid(
        validate_multiview(Some(5), &capabilities).unwrap_err(),
        "sparse multiview masks are not supported by the RHI feature contract",
    );
}

#[test]
fn contiguous_multiview_mask_is_capability_gated_not_backend_rejected() {
    // Old wgpu: accepted a contiguous mask with MULTIVIEW; old Metal: Unsupported for every
    // Some(mask).
    let mut capabilities = capabilities();
    capabilities.features |= GraphicsFeatures::MULTIVIEW;
    capabilities.limits.max_multiview_view_count = 3;
    assert!(validate_multiview(Some(7), &capabilities).is_ok());
}

fn immediate_abi(size: Option<u32>) -> MetalEntryPointAbi {
    MetalEntryPointAbi {
        id: ShaderEntryPointId::new(1, 1).expect("nonzero entry point"),
        entry_point: "compute_main".to_string(),
        function_name: "compute_main_0".to_string(),
        stage: ShaderStage::Compute,
        workgroup_size: Some([1; 3]),
        workgroup_memory_size: 0,
        threadgroup_memory_lengths: Vec::new(),
        immediate_data_size: size,
        sizes_buffer_slot: None,
        immediates_buffer_slot: size.map(|_| 0),
        bindings: Vec::new(),
        sized_bindings: Vec::new(),
        function_constant_ids: Vec::new(),
        baked_constants: Vec::new(),
    }
}

#[test]
fn immediate_data_limit_is_typed_without_changing_abi_coherence() {
    // Old wgpu: LimitExceeded(max_immediate_data_size); old Metal: ABI-shaped InvalidDescriptor even when only the declared limit was exceeded.
    let mut capabilities = capabilities();
    capabilities.limits.max_immediate_data_size = 4;
    let error = validate_immediate_size(8, &capabilities, &immediate_abi(Some(8))).unwrap_err();
    assert_limit(error, "max_immediate_data_size", 8, 4);
}

#[test]
fn dual_source_blending_regression_uses_graphics_feature_gate() {
    // Old wgpu: RequiredFeatureMissing when absent; old Metal: Unsupported even if present.
    let mut blend = acacia_rhi::BlendState::REPLACE;
    blend.color.src_factor = BlendFactor::Src1;
    let error = validate_dual_source_blending(Some(blend), GraphicsFeatures::empty()).unwrap_err();
    assert!(matches!(
        error,
        RhiError::RequiredFeatureMissing {
            feature: "DUAL_SOURCE_BLENDING"
        }
    ));
    assert!(
        validate_dual_source_blending(Some(blend), GraphicsFeatures::DUAL_SOURCE_BLENDING,).is_ok()
    );
}
