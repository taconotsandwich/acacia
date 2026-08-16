use crate::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendFactor, BufferBindingType,
    ColorTargetState, ColorWrites, CompareFunction, DepthBiasState, DepthStencilState, Fact,
    FragmentState, GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, IndexFormat,
    PrimitiveTopology, RenderPipelineDescriptor, RhiError, SamplerBindingType, ShaderEntryPointId,
    ShaderHandle, ShaderStages, StencilFaceState, StencilOperation, StorageTextureAccess,
    TextureFormat, TextureFormatCapabilities, TextureFormatFeatures, TextureSampleType,
    TextureUsages, TextureViewDimension, VertexAttribute, VertexBufferLayout, VertexFormat,
    VertexState, VertexStepMode,
};

use super::{
    add_attribute_count, add_color_attachment_bytes, validate_compute_workgroup,
    validate_dual_source_blending, validate_multiview, validate_pipeline_layouts,
    validate_render_pipeline,
};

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

fn sampled_texture_entry(count: Option<u32>) -> BindGroupLayoutEntry {
    entry(
        BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count,
    )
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
    let mut capabilities = capabilities();
    capabilities.limits.max_bind_groups = 0;
    let layout = layout(Vec::new());
    let error = validate_pipeline_layouts("pipeline", &[&layout], &capabilities).unwrap_err();
    assert_limit(error, "max_bind_groups", 1, 0);
}

macro_rules! layout_limit_tests {
    ($($test:ident => $limit:ident, $entry:expr;)+) => {
        $(
            #[test]
            fn $test() {
                let mut capabilities = capabilities();
                capabilities.limits.$limit = 0;
                let layout = layout(vec![$entry]);
                let error = validate_pipeline_layouts("pipeline", &[&layout], &capabilities)
                    .unwrap_err();
                assert_limit(error, stringify!($limit), 1, 0);
            }
        )+
    };
}

layout_limit_tests! {
    dynamic_uniform_pipeline_buffer_count_uses_typed_limit =>
        max_dynamic_uniform_buffers_per_pipeline_layout, entry(uniform(true), None);
    dynamic_storage_pipeline_buffer_count_uses_typed_limit =>
        max_dynamic_storage_buffers_per_pipeline_layout, entry(storage(true), None);
    non_sampler_pipeline_limit_is_portable_and_typed =>
        max_non_sampler_bindings, entry(uniform(false), None);
    sampled_texture_per_stage_limit_is_portable_and_typed =>
        max_sampled_textures_per_shader_stage, sampled_texture_entry(None);
    sampler_per_stage_limit_is_portable_and_typed =>
        max_samplers_per_shader_stage,
        entry(BindingType::Sampler(SamplerBindingType::Filtering), None);
    storage_buffer_per_stage_limit_is_portable_and_typed =>
        max_storage_buffers_per_shader_stage, entry(storage(false), None);
    storage_texture_per_stage_limit_is_portable_and_typed =>
        max_storage_textures_per_shader_stage,
        entry(
            BindingType::StorageTexture {
                access: StorageTextureAccess::WriteOnly,
                format: TextureFormat::Rgba8Unorm,
                view_dimension: TextureViewDimension::D2,
            },
            None,
        );
    uniform_buffer_per_stage_limit_is_portable_and_typed =>
        max_uniform_buffers_per_shader_stage, entry(uniform(false), None);
    binding_array_element_per_stage_limit_is_portable_and_typed =>
        max_binding_array_elements_per_shader_stage, sampled_texture_entry(Some(1));
}

#[test]
fn sampler_array_element_per_stage_limit_is_portable_and_typed() {
    let mut capabilities = capabilities();
    let limits = &mut capabilities.limits;
    limits.max_binding_array_elements_per_shader_stage = 1;
    limits.max_binding_array_sampler_elements_per_shader_stage = 0;
    let layout = layout(vec![entry(
        BindingType::Sampler(SamplerBindingType::Filtering),
        Some(1),
    )]);
    let error = validate_pipeline_layouts("pipeline", &[&layout], &capabilities).unwrap_err();
    assert_limit(
        error,
        "max_binding_array_sampler_elements_per_shader_stage",
        1,
        0,
    );
}

#[test]
fn workgroup_axis_limit_is_typed() {
    let mut capabilities = capabilities();
    capabilities.limits.max_compute_workgroup_size = [1; 3];
    let error = validate_compute_workgroup([2, 1, 1], 0, &capabilities).unwrap_err();
    assert_limit(error, "max_compute_workgroup_size", 2, 1);
}

#[test]
fn workgroup_invocation_limit_is_typed() {
    let mut capabilities = capabilities();
    capabilities.limits.max_compute_invocations_per_workgroup = 1;
    let error = validate_compute_workgroup([2, 1, 1], 0, &capabilities).unwrap_err();
    assert_limit(error, "max_compute_invocations_per_workgroup", 2, 1);
}

#[test]
fn workgroup_storage_limit_is_portable_and_typed() {
    let mut capabilities = capabilities();
    capabilities.limits.max_compute_workgroup_storage_size = 4;
    let error = validate_compute_workgroup([1; 3], 8, &capabilities).unwrap_err();
    assert_limit(error, "max_compute_workgroup_storage_size", 8, 4);
}

#[test]
fn vertex_buffer_count_limit_is_typed() {
    let mut capabilities = capabilities();
    capabilities.limits.max_vertex_buffers = 0;
    let mut descriptor = render_descriptor();
    descriptor.vertex.buffers.push(vertex_buffer(4, Vec::new()));
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_limit(error, "max_vertex_buffers", 1, 0);
}

#[test]
fn vertex_attribute_count_limit_is_typed() {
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
    let mut capabilities = capabilities();
    capabilities.limits.max_vertex_buffer_array_stride = 4;
    let mut descriptor = render_descriptor();
    descriptor.vertex.buffers.push(vertex_buffer(8, Vec::new()));
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_limit(error, "max_vertex_buffer_array_stride", 8, 4);
}

#[test]
fn zero_vertex_stride_is_rejected_even_without_attributes() {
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
    let error = add_attribute_count(usize::MAX, 1).unwrap_err();
    assert_invalid(error, "vertex attribute count overflows");
}

#[test]
fn strip_index_format_presence_matches_strip_topology() {
    let mut capabilities = capabilities();
    advertise_color(&mut capabilities, TextureFormat::Rgba8Unorm);
    let mut descriptor = render_descriptor();
    descriptor.fragment = Some(color_target(TextureFormat::Rgba8Unorm));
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
    let mut capabilities = capabilities();
    advertise_color(&mut capabilities, TextureFormat::Depth32Float);
    let mut descriptor = render_descriptor();
    descriptor.fragment = Some(color_target(TextureFormat::Depth32Float));
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_invalid(error, "color target format is not renderable as color");
}

#[test]
fn depth_and_stencil_state_require_matching_aspects_and_fields() {
    let mut capabilities = capabilities();
    advertise_color(&mut capabilities, TextureFormat::Stencil8);
    advertise_color(&mut capabilities, TextureFormat::Depth32Float);

    let mut descriptor = render_descriptor();
    descriptor.depth_stencil = Some(DepthStencilState {
        format: TextureFormat::Stencil8,
        depth_write_enabled: None,
        depth_compare: Some(CompareFunction::Never),
        stencil: Default::default(),
        bias: Default::default(),
    });
    assert_invalid(
        validate_render_pipeline(&descriptor, &capabilities).unwrap_err(),
        "enabled depth state requires a format with a depth aspect",
    );

    descriptor.depth_stencil = Some(DepthStencilState {
        format: TextureFormat::Depth32Float,
        depth_write_enabled: Some(false),
        depth_compare: None,
        stencil: crate::StencilState {
            front: StencilFaceState {
                compare: CompareFunction::Never,
                ..Default::default()
            },
            ..Default::default()
        },
        bias: Default::default(),
    });
    assert_invalid(
        validate_render_pipeline(&descriptor, &capabilities).unwrap_err(),
        "enabled stencil state requires a format with a stencil aspect",
    );

    descriptor.depth_stencil = Some(DepthStencilState {
        format: TextureFormat::Stencil8,
        depth_write_enabled: None,
        depth_compare: Some(CompareFunction::Always),
        stencil: Default::default(),
        bias: Default::default(),
    });
    assert!(validate_render_pipeline(&descriptor, &capabilities).is_ok());

    descriptor.depth_stencil = Some(DepthStencilState {
        format: TextureFormat::Depth32Float,
        depth_write_enabled: None,
        depth_compare: Some(CompareFunction::Always),
        stencil: Default::default(),
        bias: Default::default(),
    });
    assert_invalid(
        validate_render_pipeline(&descriptor, &capabilities).unwrap_err(),
        "depth format requires depth_write_enabled",
    );

    descriptor.depth_stencil = Some(DepthStencilState {
        format: TextureFormat::Depth32Float,
        depth_write_enabled: Some(true),
        depth_compare: None,
        stencil: Default::default(),
        bias: Default::default(),
    });
    assert_invalid(
        validate_render_pipeline(&descriptor, &capabilities).unwrap_err(),
        "depth writes and stencil depth-fail operations require depth_compare",
    );

    descriptor.depth_stencil = Some(DepthStencilState {
        format: TextureFormat::Depth32Float,
        depth_write_enabled: Some(false),
        depth_compare: None,
        stencil: crate::StencilState {
            front: StencilFaceState {
                depth_fail_op: StencilOperation::Replace,
                ..Default::default()
            },
            ..Default::default()
        },
        bias: Default::default(),
    });
    assert_invalid(
        validate_render_pipeline(&descriptor, &capabilities).unwrap_err(),
        "depth writes and stencil depth-fail operations require depth_compare",
    );

    descriptor.depth_stencil.as_mut().unwrap().stencil = Default::default();
    assert!(validate_render_pipeline(&descriptor, &capabilities).is_ok());
}

#[test]
fn render_pipeline_requires_an_attachment_but_accepts_depth_only() {
    let mut capabilities = capabilities();
    let mut descriptor = render_descriptor();
    assert_invalid(
        validate_render_pipeline(&descriptor, &capabilities).unwrap_err(),
        "render pipeline has no color or depth/stencil attachment",
    );

    advertise_color(&mut capabilities, TextureFormat::Depth32Float);
    descriptor.depth_stencil = Some(DepthStencilState {
        format: TextureFormat::Depth32Float,
        depth_write_enabled: Some(false),
        depth_compare: None,
        stencil: Default::default(),
        bias: Default::default(),
    });
    assert!(validate_render_pipeline(&descriptor, &capabilities).is_ok());
}

#[test]
fn depth_bias_requires_triangle_topology() {
    let mut capabilities = capabilities();
    advertise_color(&mut capabilities, TextureFormat::Depth32Float);
    let mut descriptor = render_descriptor();
    descriptor.primitive.topology = PrimitiveTopology::LineList;
    descriptor.depth_stencil = Some(DepthStencilState {
        format: TextureFormat::Depth32Float,
        depth_write_enabled: Some(false),
        depth_compare: None,
        stencil: Default::default(),
        bias: DepthBiasState {
            constant: 1,
            ..Default::default()
        },
    });
    assert_invalid(
        validate_render_pipeline(&descriptor, &capabilities).unwrap_err(),
        "depth bias requires a triangle topology",
    );

    descriptor.primitive.topology = PrimitiveTopology::TriangleList;
    assert!(validate_render_pipeline(&descriptor, &capabilities).is_ok());
}

#[test]
fn color_target_count_limit_is_typed() {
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
    let error = add_color_attachment_bytes(u32::MAX, TextureFormat::R8Unorm).unwrap_err();
    assert_invalid(error, "color attachment byte cost overflows");
}

#[test]
fn partial_sample_mask_regression_is_rejected() {
    let mut capabilities = capabilities();
    advertise_color(&mut capabilities, TextureFormat::Rgba8Unorm);
    let mut descriptor = render_descriptor();
    descriptor.fragment = Some(color_target(TextureFormat::Rgba8Unorm));
    descriptor.multisample.mask = 0b0101;
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert!(matches!(
        error,
        RhiError::InvalidDescriptor {
            object: "render pipeline",
            ..
        }
    ));
    descriptor.multisample.mask = u64::MAX;
    assert!(validate_render_pipeline(&descriptor, &capabilities).is_ok());
}

#[test]
fn zero_multiview_mask_uses_descriptor_error() {
    assert_invalid(
        validate_multiview(Some(0), &capabilities()).unwrap_err(),
        "multiview mask is zero",
    );
}

#[test]
fn multiview_requires_the_graphics_feature() {
    assert!(matches!(
        validate_multiview(Some(1), &capabilities()).unwrap_err(),
        RhiError::RequiredFeatureMissing {
            feature: "MULTIVIEW"
        }
    ));
}

#[test]
fn multiview_count_uses_typed_limit() {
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
    let mut capabilities = capabilities();
    capabilities.features |= GraphicsFeatures::MULTIVIEW;
    capabilities.limits.max_multiview_view_count = 3;
    assert!(validate_multiview(Some(7), &capabilities).is_ok());
}

#[test]
fn dual_source_blending_regression_uses_graphics_feature_gate() {
    let mut blend = crate::BlendState::REPLACE;
    blend.color.src_factor = BlendFactor::Src1;
    let error = validate_dual_source_blending(Some(blend), GraphicsFeatures::empty()).unwrap_err();
    assert!(matches!(
        error,
        RhiError::RequiredFeatureMissing {
            feature: "DUAL_SOURCE_BLENDING"
        }
    ));
    assert!(
        validate_dual_source_blending(Some(blend), GraphicsFeatures::DUAL_SOURCE_BLENDING).is_ok()
    );
}
