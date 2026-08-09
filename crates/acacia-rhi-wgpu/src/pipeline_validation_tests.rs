use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, Fact,
    GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, RenderPipelineDescriptor, RhiError,
    ShaderEntryPointId, ShaderHandle, ShaderStages, VertexBufferLayout, VertexState,
    VertexStepMode,
};

use super::*;

fn capabilities() -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits::default(),
        formats: Vec::new(),
        timestamp_period_picoseconds: Fact::unavailable(),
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

#[test]
fn non_sampler_pipeline_limit_now_uses_the_typed_variant() {
    // Old wgpu: InvalidDescriptor("pipeline exceeds max_non_sampler_bindings"); old Metal: accepted the excess binding.
    let mut capabilities = capabilities();
    capabilities.limits.max_non_sampler_bindings = 0;
    let layout = BindGroupLayoutDescriptor {
        label: None,
        entries: vec![BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    };
    let error = validate_pipeline_layouts("pipeline", &[&layout], &capabilities).unwrap_err();
    assert_limit(error, "max_non_sampler_bindings", 1, 0);
}

#[test]
fn workgroup_axis_limit_now_uses_the_typed_variant() {
    // Old wgpu: InvalidDescriptor("shader workgroup dimension exceeds the device limit"); old Metal: aggregate InvalidDescriptor for size or memory.
    let mut capabilities = capabilities();
    capabilities.limits.max_compute_workgroup_size = [1; 3];
    let error = validate_compute_workgroup([2, 1, 1], 0, &capabilities).unwrap_err();
    assert_limit(error, "max_compute_workgroup_size", 2, 1);
}

#[test]
fn workgroup_storage_limit_is_checked_and_typed() {
    // Old wgpu: omitted the storage check; old Metal: aggregate InvalidDescriptor for size or memory.
    let mut capabilities = capabilities();
    capabilities.limits.max_compute_workgroup_storage_size = 4;
    let error = validate_compute_workgroup([1; 3], 8, &capabilities).unwrap_err();
    assert_limit(error, "max_compute_workgroup_storage_size", 8, 4);
}

#[test]
fn vertex_stride_limit_now_uses_the_typed_variant() {
    // Old wgpu: aggregate InvalidDescriptor for zero, alignment, or limit; old Metal: aggregate InvalidDescriptor for attribute count, stride, or offset.
    let mut capabilities = capabilities();
    capabilities.limits.max_vertex_buffer_array_stride = 4;
    let mut descriptor = render_descriptor();
    descriptor.vertex.buffers.push(VertexBufferLayout {
        array_stride: 8,
        step_mode: VertexStepMode::Vertex,
        attributes: Vec::new(),
    });
    let error = validate_render_pipeline(&descriptor, &capabilities).unwrap_err();
    assert_limit(error, "max_vertex_buffer_array_stride", 8, 4);
}

#[test]
fn partial_sample_mask_regression_is_rejected() {
    // Old wgpu: accepted and forwarded the mask to wgpu::MultisampleState; old Metal: InvalidDescriptor.
    let capabilities = capabilities();
    let mut descriptor = render_descriptor();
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
