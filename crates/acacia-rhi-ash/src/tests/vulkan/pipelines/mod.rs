use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, ComputePipelineDescriptor, Fact,
    GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, ObjectHandle, PipelineConstant, PipelineConstantValue,
    RhiDevice, RhiError, SamplerBindingType, ShaderAbiEntry, ShaderBindingArray, ShaderBindingType, ShaderEntryPointId,
    ShaderStage, ShaderStages,
    validation::{ShaderBindingRequirement, ValidationResolver},
};

use crate::vulkan::live_device::live_adapter;
use crate::{VulkanBindingMap, VulkanEntryPointExtension};

use super::super::pipeline_validation::{
    prepare_shader_stage, validate_immediate_size, validate_shader_bindings, validate_vulkan_descriptor_limits,
};
use super::super::{
    shader_interfaces::ShaderEntryInterface,
    shader_reflection::{NativeShaderEntry, ShaderBinding, ShaderBindingKey},
    shaders::test_compute_shader_descriptor,
};

fn entry() -> NativeShaderEntry {
    NativeShaderEntry {
        abi: ShaderAbiEntry {
            id: ShaderEntryPointId::new(2, 3).unwrap(),
            stage: ShaderStage::Compute,
            emitted_symbol: "compute_main".to_string(),
            extension: VulkanEntryPointExtension {
                workgroup_size: Some([8, 1, 1]),
                workgroup_memory_size: 32,
                push_constant_size: Some(16),
                bindings: vec![VulkanBindingMap {
                    group: 0,
                    binding: 2,
                    descriptor_set: 0,
                    descriptor_binding: 2,
                }],
                sized_bindings: Vec::new(),
                buffer_binding_requirements: Vec::new(),
                baked_constants: vec![PipelineConstant {
                    id: 7,
                    value: PipelineConstantValue::U32(11),
                }],
            },
        },
        bindings: vec![ShaderBinding {
            key: ShaderBindingKey {
                descriptor_set: 0,
                binding: 2,
            },
            array: ShaderBindingArray::None,
            ty: ShaderBindingType::Buffer {
                ty: BufferBindingType::Uniform,
                minimum_size: 64,
            },
        }],
        sampling_pairs: Vec::new(),
        interface: ShaderEntryInterface::default(),
    }
}

fn layout() -> BindGroupLayoutDescriptor {
    BindGroupLayoutDescriptor {
        label: None,
        entries: vec![BindGroupLayoutEntry {
            binding: 2,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    }
}

fn capabilities() -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: GraphicsFeatures::IMMEDIATE_DATA,
        limits: GraphicsLimits {
            max_immediate_data_size: 32,
            ..GraphicsLimits::default()
        },
        formats: Vec::new(),
        timestamp_period_picoseconds: Fact::unavailable(),
    }
}

#[test]
fn shader_stage_requires_exact_baked_constants_and_identity_bindings() {
    let entry = entry();
    let constant = PipelineConstant {
        id: 7,
        value: PipelineConstantValue::U32(11),
    };
    let prepared = prepare_shader_stage(
        "compute pipeline",
        std::slice::from_ref(&entry),
        entry.abi.id,
        ShaderStage::Compute,
        &[constant],
    )
    .unwrap();
    assert_eq!(prepared.abi.emitted_symbol, "compute_main");

    assert!(
        prepare_shader_stage(
            "compute pipeline",
            std::slice::from_ref(&entry),
            entry.abi.id,
            ShaderStage::Compute,
            &[]
        )
        .is_err()
    );
    let mut remapped = entry;
    remapped.abi.extension.bindings[0].descriptor_binding = 4;
    let RhiError::ShaderRejected(source) = prepare_shader_stage(
        "compute pipeline",
        &[remapped.clone()],
        remapped.abi.id,
        ShaderStage::Compute,
        &[constant],
    )
    .unwrap_err() else {
        panic!("expected ShaderRejected");
    };
    assert!(matches!(
        source.downcast_ref::<crate::AshShaderError>(),
        Some(crate::AshShaderError::NonIdentityDescriptorBindingMap {
            group: 0,
            binding: 2,
            descriptor_set: 0,
            descriptor_binding: 4,
            ..
        })
    ));
}

#[test]
fn shader_bindings_return_neutral_buffer_requirements() {
    let entry = entry();
    let layout = layout();
    let requirements =
        validate_shader_bindings("compute pipeline", &[&layout], &[(&entry, ShaderStages::COMPUTE)]).unwrap();
    assert_eq!(
        requirements,
        [ShaderBindingRequirement {
            group: 0,
            binding: 2,
            minimum_buffer_size: Some(64),
        }]
    );

    let mut hidden = layout;
    hidden.entries[0].visibility = ShaderStages::VERTEX;
    assert!(validate_shader_bindings("compute pipeline", &[&hidden], &[(&entry, ShaderStages::COMPUTE)]).is_err());
}

#[test]
fn immediate_data_size_returns_the_native_stage_range() {
    let entry = entry();
    assert_eq!(
        validate_immediate_size(
            "compute pipeline",
            16,
            &capabilities(),
            &[(&entry, ShaderStages::COMPUTE)]
        )
        .unwrap(),
        ShaderStages::COMPUTE
    );
    assert!(
        validate_immediate_size(
            "compute pipeline",
            0,
            &capabilities(),
            &[(&entry, ShaderStages::COMPUTE)]
        )
        .is_err()
    );

    let mut small_limit = capabilities();
    small_limit.limits.max_immediate_data_size = 8;
    assert!(matches!(
        validate_immediate_size("compute pipeline", 16, &small_limit, &[(&entry, ShaderStages::COMPUTE)]),
        Err(RhiError::LimitExceeded {
            name: "max_immediate_data_size",
            required: 16,
            supported: 8,
        })
    ));
}

#[test]
fn native_descriptor_limits_count_arrays_with_scalar_bindings() {
    let mut array_layout = layout();
    array_layout.entries[0].count = Some(4);
    let scalar_layout = layout();
    let limits = ash::vk::PhysicalDeviceLimits {
        max_per_stage_descriptor_uniform_buffers: 4,
        max_descriptor_set_uniform_buffers: 8,
        max_per_stage_resources: 8,
        ..Default::default()
    };

    assert!(matches!(
        validate_vulkan_descriptor_limits(&[&array_layout, &scalar_layout], &limits, 0),
        Err(RhiError::LimitExceeded {
            name: "maxPerStageDescriptorUniformBuffers",
            required: 5,
            supported: 4,
        })
    ));

    let mut fragment_layout = layout();
    fragment_layout.entries[0].visibility = ShaderStages::FRAGMENT;
    let limits = ash::vk::PhysicalDeviceLimits {
        max_per_stage_descriptor_uniform_buffers: 1,
        max_descriptor_set_uniform_buffers: 1,
        max_per_stage_resources: 1,
        ..Default::default()
    };
    assert!(matches!(
        validate_vulkan_descriptor_limits(&[&fragment_layout], &limits, 1),
        Err(RhiError::LimitExceeded {
            name: "maxPerStageResources",
            required: 2,
            supported: 1,
        })
    ));
}

#[test]
fn standalone_samplers_do_not_count_as_native_stage_resources() {
    let sampler_layout = BindGroupLayoutDescriptor {
        label: None,
        entries: vec![BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Sampler(SamplerBindingType::NonFiltering),
            count: Some(8),
        }],
    };
    let limits = ash::vk::PhysicalDeviceLimits {
        max_per_stage_descriptor_samplers: 8,
        max_descriptor_set_samplers: 8,
        max_per_stage_resources: 0,
        ..Default::default()
    };

    validate_vulkan_descriptor_limits(&[&sampler_layout], &limits, 0)
        .expect("standalone samplers are excluded from maxPerStageResources");
}

#[test]
fn live_compute_pipeline_creates_and_resolves() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let shader = device
        .create_shader(&test_compute_shader_descriptor())
        .expect("the validated shader module is created");
    let descriptor = ComputePipelineDescriptor {
        label: Some("live compute pipeline".into()),
        bind_group_layouts: Vec::new(),
        immediate_data_size: 0,
        shader,
        entry_point: ShaderEntryPointId::new(1, 1).unwrap(),
        constants: Vec::new(),
    };
    let pipeline = device
        .create_compute_pipeline(&descriptor)
        .expect("the Vulkan compute pipeline is created");

    let resolved = device.resolve_compute_pipeline(pipeline).unwrap();
    assert_eq!(resolved.descriptor.as_ref(), &descriptor);
    assert!(resolved.binding_requirements.is_empty());

    device.destroy(ObjectHandle::ComputePipeline(pipeline)).unwrap();
    device.destroy(ObjectHandle::Shader(shader)).unwrap();
}
