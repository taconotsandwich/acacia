use acacia_rhi::{
    BufferBindingType, ColorTargetState, ColorWrites, FragmentState, GraphicsFeatures, ObjectHandle, PrimitiveTopology,
    RenderPipelineDescriptor, RhiDevice, RhiError, ShaderAbiEntry, ShaderBindingArray, ShaderBindingType,
    ShaderEntryPointId, ShaderStage, TextureFormat, VertexAttribute, VertexBufferLayout, VertexFormat, VertexState,
    VertexStepMode, validation::ValidationResolver,
};

use crate::VulkanEntryPointExtension;
use crate::vulkan::live_device::live_adapter;

use super::super::render_pipeline_validation::validate_render_shader_interfaces_for_test;
use super::super::{
    shader_interfaces::{ShaderEntryInterface, ShaderLocationIo, ShaderNumericType},
    shader_reflection::{NativeShaderEntry, ShaderBinding, ShaderBindingKey},
    shaders::test_render_shader_descriptor,
};

fn render_entry(stage: ShaderStage, id: u64, symbol: &str) -> NativeShaderEntry {
    NativeShaderEntry {
        abi: ShaderAbiEntry {
            id: ShaderEntryPointId::new(1, id).unwrap(),
            stage,
            emitted_symbol: symbol.to_string(),
            extension: VulkanEntryPointExtension {
                workgroup_size: None,
                workgroup_memory_size: 0,
                push_constant_size: None,
                bindings: Vec::new(),
                sized_bindings: Vec::new(),
                buffer_binding_requirements: Vec::new(),
                baked_constants: Vec::new(),
            },
        },
        bindings: Vec::new(),
        sampling_pairs: Vec::new(),
        interface: ShaderEntryInterface::default(),
    }
}

fn render_descriptor() -> RenderPipelineDescriptor {
    RenderPipelineDescriptor {
        label: None,
        bind_group_layouts: Vec::new(),
        immediate_data_size: 0,
        vertex: VertexState {
            shader: acacia_rhi::ShaderHandle::PLACEHOLDER,
            entry_point: ShaderEntryPointId::new(1, 1).unwrap(),
            buffers: Vec::new(),
            constants: Vec::new(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(FragmentState {
            shader: acacia_rhi::ShaderHandle::PLACEHOLDER,
            entry_point: ShaderEntryPointId::new(1, 2).unwrap(),
            targets: vec![Some(ColorTargetState {
                format: TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            constants: Vec::new(),
        }),
        multiview_mask: None,
    }
}

fn location(location: u32, scalar: crate::vulkan::shader_interfaces::ShaderScalar, components: u8) -> ShaderLocationIo {
    ShaderLocationIo {
        location,
        blend_src: None,
        ty: ShaderNumericType { scalar, components },
        interpolation: Some(crate::vulkan::shader_interfaces::ShaderInterpolation::Perspective),
        sampling: Some(crate::vulkan::shader_interfaces::ShaderSampling::Center),
        per_primitive: false,
    }
}

fn render_limits() -> ash::vk::PhysicalDeviceLimits {
    ash::vk::PhysicalDeviceLimits {
        max_vertex_input_attributes: 16,
        max_vertex_input_attribute_offset: 2_047,
        max_vertex_output_components: 128,
        max_fragment_input_components: 128,
        max_fragment_output_attachments: 8,
        max_fragment_combined_output_resources: 16,
        ..Default::default()
    }
}

#[test]
fn render_interfaces_link_locations_and_color_outputs() {
    let descriptor = render_descriptor();
    let mut vertex = render_entry(ShaderStage::Vertex, 1, "vs");
    vertex
        .interface
        .outputs
        .push(location(0, crate::vulkan::shader_interfaces::ShaderScalar::F32, 4));
    let mut fragment = render_entry(ShaderStage::Fragment, 2, "fs");
    fragment
        .interface
        .inputs
        .push(location(0, crate::vulkan::shader_interfaces::ShaderScalar::F32, 4));
    fragment.interface.outputs.push(ShaderLocationIo {
        interpolation: None,
        sampling: None,
        ..location(0, crate::vulkan::shader_interfaces::ShaderScalar::F32, 4)
    });

    validate_render_shader_interfaces_for_test(&descriptor, &vertex, Some(&fragment), &render_limits(), 0, true, true)
        .unwrap();

    fragment.interface.inputs[0].ty.scalar = crate::vulkan::shader_interfaces::ShaderScalar::U32;
    assert!(
        validate_render_shader_interfaces_for_test(
            &descriptor,
            &vertex,
            Some(&fragment),
            &render_limits(),
            0,
            true,
            true,
        )
        .is_err()
    );
}

#[test]
fn fragment_color_format_must_match_the_output_class() {
    let mut descriptor = render_descriptor();
    descriptor.fragment.as_mut().unwrap().targets[0]
        .as_mut()
        .unwrap()
        .format = TextureFormat::Rgba8Uint;
    let vertex = render_entry(ShaderStage::Vertex, 1, "vs");
    let mut fragment = render_entry(ShaderStage::Fragment, 2, "fs");
    fragment.interface.outputs.push(ShaderLocationIo {
        interpolation: None,
        sampling: None,
        ..location(0, crate::vulkan::shader_interfaces::ShaderScalar::F32, 4)
    });

    assert!(
        validate_render_shader_interfaces_for_test(
            &descriptor,
            &vertex,
            Some(&fragment),
            &render_limits(),
            0,
            true,
            true,
        )
        .is_err()
    );
}

#[test]
fn point_lists_require_reflected_point_size() {
    let mut descriptor = render_descriptor();
    descriptor.primitive.topology = PrimitiveTopology::PointList;
    let mut vertex = render_entry(ShaderStage::Vertex, 1, "vs");
    descriptor.fragment = None;

    assert!(
        validate_render_shader_interfaces_for_test(&descriptor, &vertex, None, &render_limits(), 0, true, true,)
            .is_err()
    );
    vertex.interface.writes_point_size = true;
    assert!(
        validate_render_shader_interfaces_for_test(&descriptor, &vertex, None, &render_limits(), 0, true, true,)
            .is_ok()
    );
}

#[test]
fn native_inter_stage_component_limits_include_locations_and_built_ins() {
    let descriptor = render_descriptor();
    let mut vertex = render_entry(ShaderStage::Vertex, 1, "vs");
    vertex
        .interface
        .outputs
        .push(location(1, crate::vulkan::shader_interfaces::ShaderScalar::F32, 4));
    vertex.interface.output_built_in_components = 1;
    let mut fragment = render_entry(ShaderStage::Fragment, 2, "fs");
    fragment
        .interface
        .inputs
        .push(location(1, crate::vulkan::shader_interfaces::ShaderScalar::F32, 4));
    let limits = ash::vk::PhysicalDeviceLimits {
        max_vertex_input_attributes: 16,
        max_vertex_input_attribute_offset: 2_047,
        max_vertex_output_components: 8,
        max_fragment_input_components: 8,
        ..Default::default()
    };

    assert!(matches!(
        validate_render_shader_interfaces_for_test(&descriptor, &vertex, Some(&fragment), &limits, 0, true, true,),
        Err(RhiError::LimitExceeded {
            name: "maxVertexOutputComponents",
            required: 9,
            supported: 8,
        })
    ));

    vertex.interface.output_built_in_components = 0;
    fragment.interface.input_built_in_components = 1;
    assert!(matches!(
        validate_render_shader_interfaces_for_test(&descriptor, &vertex, Some(&fragment), &limits, 0, true, true,),
        Err(RhiError::LimitExceeded {
            name: "maxFragmentInputComponents",
            required: 9,
            supported: 8,
        })
    ));
}

#[test]
fn native_fragment_output_limits_include_storage_and_vendor_workarounds() {
    let descriptor = render_descriptor();
    let vertex = render_entry(ShaderStage::Vertex, 1, "vs");
    let mut fragment = render_entry(ShaderStage::Fragment, 2, "fs");
    fragment.interface.outputs.push(ShaderLocationIo {
        interpolation: None,
        sampling: None,
        ..location(2, crate::vulkan::shader_interfaces::ShaderScalar::F32, 4)
    });
    fragment.bindings.push(ShaderBinding {
        key: ShaderBindingKey {
            descriptor_set: 0,
            binding: 0,
        },
        array: ShaderBindingArray::None,
        ty: ShaderBindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: false },
            minimum_size: 4,
        },
    });
    let mut limits = render_limits();
    limits.max_fragment_output_attachments = 2;
    assert!(matches!(
        validate_render_shader_interfaces_for_test(&descriptor, &vertex, Some(&fragment), &limits, 0, true, true,),
        Err(RhiError::LimitExceeded {
            name: "maxFragmentOutputAttachments",
            required: 3,
            supported: 2,
        })
    ));

    limits.max_fragment_output_attachments = 3;
    limits.max_fragment_combined_output_resources = 1;
    for vendor_id in [0x13b5, 0] {
        assert!(matches!(
            validate_render_shader_interfaces_for_test(
                &descriptor,
                &vertex,
                Some(&fragment),
                &limits,
                vendor_id,
                true,
                true,
            ),
            Err(RhiError::LimitExceeded {
                name: "maxFragmentCombinedOutputResources",
                required: 2,
                supported: 1,
            })
        ));
    }
    for vendor_id in [0x8086, 0x10de, 0x1002, 0x1010] {
        validate_render_shader_interfaces_for_test(
            &descriptor,
            &vertex,
            Some(&fragment),
            &limits,
            vendor_id,
            true,
            true,
        )
        .unwrap();
    }
}

#[test]
fn live_render_pipeline_creates_and_resolves() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let shader = device
        .create_shader(&test_render_shader_descriptor())
        .expect("the validated render shader module is created");
    let descriptor = RenderPipelineDescriptor {
        label: Some("live render pipeline".into()),
        bind_group_layouts: Vec::new(),
        immediate_data_size: 0,
        vertex: VertexState {
            shader,
            entry_point: ShaderEntryPointId::new(1, 1).unwrap(),
            buffers: Vec::new(),
            constants: Vec::new(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(FragmentState {
            shader,
            entry_point: ShaderEntryPointId::new(1, 2).unwrap(),
            targets: vec![Some(ColorTargetState {
                format: TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            constants: Vec::new(),
        }),
        multiview_mask: None,
    };
    let pipeline = device
        .create_render_pipeline(&descriptor)
        .expect("the Vulkan render pipeline is created");

    let resolved = device.resolve_render_pipeline(pipeline).unwrap();
    assert_eq!(resolved.descriptor.as_ref(), &descriptor);
    assert!(resolved.binding_requirements.is_empty());

    device.destroy(ObjectHandle::RenderPipeline(pipeline)).unwrap();
    device.destroy(ObjectHandle::Shader(shader)).unwrap();
}

#[test]
fn live_render_pipeline_accepts_non_zero_depth_bias_clamp_when_supported() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    // SAFETY: `device.owner` holds a valid live Vulkan instance and physical device handle.
    let supported_features = unsafe {
        device
            .owner
            .instance()
            .raw()
            .get_physical_device_features(device.owner.physical_device())
    };
    if supported_features.depth_bias_clamp == ash::vk::FALSE {
        return;
    }
    assert!(device.owner.depth_bias_clamp());
    let shader = device
        .create_shader(&test_render_shader_descriptor())
        .expect("render shader created");
    let descriptor = RenderPipelineDescriptor {
        label: Some("depth bias clamp pipeline".into()),
        bind_group_layouts: Vec::new(),
        immediate_data_size: 0,
        vertex: VertexState {
            shader,
            entry_point: ShaderEntryPointId::new(1, 1).unwrap(),
            buffers: Vec::new(),
            constants: Vec::new(),
        },
        primitive: Default::default(),
        depth_stencil: Some(acacia_rhi::DepthStencilState {
            format: TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(acacia_core::CompareFunction::Always),
            stencil: acacia_rhi::StencilState::default(),
            bias: acacia_rhi::DepthBiasState {
                constant: 0,
                slope_scale: 0.0,
                clamp: 0.25,
            },
        }),
        multisample: Default::default(),
        fragment: Some(FragmentState {
            shader,
            entry_point: ShaderEntryPointId::new(1, 2).unwrap(),
            targets: vec![Some(ColorTargetState {
                format: TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            constants: Vec::new(),
        }),
        multiview_mask: None,
    };
    let pipeline = device
        .create_render_pipeline(&descriptor)
        .expect("pipeline with non-zero depth bias clamp succeeds");
    device.destroy(ObjectHandle::RenderPipeline(pipeline)).unwrap();
    device.destroy(ObjectHandle::Shader(shader)).unwrap();
}

#[test]
fn vertex_attribute_offset_limit_allows_exact_maximum_and_rejects_above() {
    let mut limits = render_limits();
    limits.max_vertex_input_attribute_offset = 64;

    let mut descriptor = render_descriptor();
    descriptor.fragment = None;
    let mut vertex = render_entry(ShaderStage::Vertex, 1, "vs");
    vertex
        .interface
        .inputs
        .push(location(0, super::super::shader_interfaces::ShaderScalar::F32, 4));

    descriptor.vertex.buffers = vec![VertexBufferLayout::new(
        128,
        VertexStepMode::Vertex,
        vec![VertexAttribute {
            format: VertexFormat::Float32x4,
            offset: 64,
            shader_location: 0,
        }],
    )];
    validate_render_shader_interfaces_for_test(&descriptor, &vertex, None, &limits, 0, true, true)
        .expect("attribute offset equal to maxVertexInputAttributeOffset is valid");

    descriptor.vertex.buffers[0].attributes[0].offset = 65;
    let error = validate_render_shader_interfaces_for_test(&descriptor, &vertex, None, &limits, 0, true, true)
        .expect_err("attribute offset exceeding maxVertexInputAttributeOffset is rejected");
    assert!(
        matches!(
            error,
            RhiError::LimitExceeded {
                name: "maxVertexInputAttributeOffset",
                required: 65,
                supported: 64,
            }
        ),
        "expected maxVertexInputAttributeOffset LimitExceeded, got {error:?}",
    );
}

#[test]
fn uint_vertex_formats_match_u32_shader_inputs() {
    let cases = [
        (VertexFormat::Uint8x2, 2),
        (VertexFormat::Uint8x4, 4),
        (VertexFormat::Uint16x2, 2),
        (VertexFormat::Uint16x4, 4),
        (VertexFormat::Uint32, 1),
        (VertexFormat::Uint32x2, 2),
        (VertexFormat::Uint32x3, 3),
        (VertexFormat::Uint32x4, 4),
    ];

    for (format, components) in cases {
        let mut descriptor = render_descriptor();
        descriptor.fragment = None;
        descriptor.vertex.buffers = vec![VertexBufferLayout::new(
            16,
            VertexStepMode::Vertex,
            vec![VertexAttribute {
                format,
                offset: 0,
                shader_location: 0,
            }],
        )];

        let mut vertex = render_entry(ShaderStage::Vertex, 1, "vs");
        vertex.interface.inputs.push(location(
            0,
            super::super::shader_interfaces::ShaderScalar::U32,
            components,
        ));
        validate_render_shader_interfaces_for_test(&descriptor, &vertex, None, &render_limits(), 0, true, true)
            .unwrap_or_else(|error| panic!("{format:?} should match u32 shader input: {error:?}"));

        vertex.interface.inputs[0].ty.scalar = super::super::shader_interfaces::ShaderScalar::F32;
        assert!(
            validate_render_shader_interfaces_for_test(&descriptor, &vertex, None, &render_limits(), 0, true, true)
                .is_err(),
            "{format:?} should be rejected against an f32 shader input",
        );
    }
}
