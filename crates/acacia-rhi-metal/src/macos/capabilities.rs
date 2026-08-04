use acacia_rhi::{
    AdapterInfo, AddressSpace, BackendId, DeviceClass, Fact, GraphicsCapabilities,
    GraphicsFeatures, GraphicsLimitRequirements, GraphicsLimits, GraphicsRequirements,
    MemoryHeapInfo, MemoryPropertyFlags, PowerClass, QueueCapabilities, QueueInfo, RhiError,
    RhiResult,
};
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLDevice, MTLDeviceLocation, MTLGPUFamily};

use super::formats::format_capabilities;

pub(crate) fn adapter_info(index: u32, device: &ProtocolObject<dyn MTLDevice>) -> AdapterInfo {
    let unified = device.hasUnifiedMemory();
    let low_power = device.isLowPower();
    let removable = device.isRemovable();
    let headless = device.isHeadless();
    let location = device.location();
    let class = device_class(location, low_power, removable);
    let capabilities = capabilities(device);
    AdapterInfo {
        backend: BackendId::METAL,
        backend_adapter_index: index,
        name: device.name().to_string(),
        vendor_id: None,
        device_id: None,
        driver: Some(format!("Metal registry {:#x}", device.registryID())),
        device_class: class,
        address_space: Fact::exact(if unified {
            AddressSpace::Unified
        } else {
            AddressSpace::Separate
        }),
        power_class: Fact::inferred(if low_power {
            PowerClass::Efficiency
        } else if headless || matches!(class, DeviceClass::Discrete | DeviceClass::External) {
            PowerClass::Performance
        } else {
            PowerClass::Balanced
        }),
        removable: Fact::exact(removable),
        headless: Fact::exact(headless),
        queues: vec![QueueInfo {
            family_index: 0,
            queue_count: 1,
            capabilities: QueueCapabilities::GRAPHICS
                | QueueCapabilities::COMPUTE
                | QueueCapabilities::TRANSFER
                | QueueCapabilities::PRESENT,
        }],
        memory_heaps: memory_heaps(device, unified),
        capabilities,
    }
}

fn device_class(location: MTLDeviceLocation, low_power: bool, removable: bool) -> DeviceClass {
    if removable || location == MTLDeviceLocation::External {
        DeviceClass::External
    } else if low_power {
        DeviceClass::Integrated
    } else if location == MTLDeviceLocation::BuiltIn || location == MTLDeviceLocation::Slot {
        DeviceClass::Discrete
    } else {
        DeviceClass::Other
    }
}

fn memory_heaps(device: &ProtocolObject<dyn MTLDevice>, unified: bool) -> Vec<MemoryHeapInfo> {
    let budget = device.recommendedMaxWorkingSetSize();
    let used = device.currentAllocatedSize() as u64;
    if unified {
        vec![MemoryHeapInfo {
            index: 0,
            properties: MemoryPropertyFlags::DEVICE_LOCAL
                | MemoryPropertyFlags::HOST_VISIBLE
                | MemoryPropertyFlags::HOST_COHERENT,
            budget_bytes: Fact::estimated(budget),
            used_bytes: Fact::exact(used),
        }]
    } else {
        vec![
            MemoryHeapInfo {
                index: 0,
                properties: MemoryPropertyFlags::DEVICE_LOCAL,
                budget_bytes: Fact::estimated(budget),
                used_bytes: Fact::exact(used),
            },
            MemoryHeapInfo {
                index: 1,
                properties: MemoryPropertyFlags::HOST_VISIBLE | MemoryPropertyFlags::HOST_COHERENT,
                budget_bytes: Fact::unavailable(),
                used_bytes: Fact::unavailable(),
            },
        ]
    }
}

fn capabilities(device: &ProtocolObject<dyn MTLDevice>) -> GraphicsCapabilities {
    let apple_family = (MTLGPUFamily::Apple1.0..=MTLGPUFamily::Apple10.0)
        .any(|family| device.supportsFamily(MTLGPUFamily(family)));
    let bc = device.supportsBCTextureCompression();
    let samples: Vec<u32> = [1, 2, 4, 8, 16]
        .into_iter()
        .filter(|count| device.supportsTextureSampleCount(*count as usize))
        .collect();
    let thread_size = device.maxThreadsPerThreadgroup();
    let max_buffer_size = device.maxBufferLength() as u64;
    let mut features = GraphicsFeatures::INDIRECT_FIRST_INSTANCE
        | GraphicsFeatures::MULTI_DRAW_INDIRECT
        | GraphicsFeatures::DEPTH_CLIP_CONTROL
        | GraphicsFeatures::IMMEDIATE_DATA
        | GraphicsFeatures::SHADER_F16
        | GraphicsFeatures::TEXTURE_FORMAT_16BIT_NORM
        | GraphicsFeatures::CUBE_ARRAY_TEXTURES
        | GraphicsFeatures::COMPARISON_SAMPLERS
        | GraphicsFeatures::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        | GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO
        | GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER;
    if bc {
        features |= GraphicsFeatures::TEXTURE_COMPRESSION_BC;
    }
    if apple_family {
        features |=
            GraphicsFeatures::TEXTURE_COMPRESSION_ETC2 | GraphicsFeatures::TEXTURE_COMPRESSION_ASTC;
    }
    if device.supports32BitFloatFiltering() {
        features |= GraphicsFeatures::FLOAT32_FILTERABLE;
    }
    GraphicsCapabilities {
        features,
        limits: GraphicsLimits {
            max_texture_dimension_1d: 16_384,
            max_texture_dimension_2d: 16_384,
            max_texture_dimension_3d: 2_048,
            max_texture_array_layers: 2_048,
            // Metal has no bind-group object: the baked ABI flattens every
            // (group, binding) pair onto a per-stage buffer/texture/sampler
            // slot, and those real budgets are advertised below and enforced
            // per pipeline. The group count is therefore a software bound, and
            // the material stack requires at least seven.
            max_bind_groups: 8,
            max_bindings_per_bind_group: 96,
            max_binding_array_elements_per_shader_stage: 0,
            max_binding_array_sampler_elements_per_shader_stage: 0,
            max_sampled_textures_per_shader_stage: 128,
            max_samplers_per_shader_stage: 16,
            max_storage_buffers_per_shader_stage: 31,
            max_storage_textures_per_shader_stage: 8,
            max_uniform_buffers_per_shader_stage: 31,
            max_dynamic_uniform_buffers_per_pipeline_layout: 8,
            max_dynamic_storage_buffers_per_pipeline_layout: 8,
            max_uniform_buffer_binding_size: max_buffer_size,
            max_storage_buffer_binding_size: max_buffer_size,
            min_uniform_buffer_offset_alignment: 256,
            min_storage_buffer_offset_alignment: 256,
            max_buffer_size,
            max_vertex_buffers: 8,
            max_vertex_attributes: 31,
            max_vertex_buffer_array_stride: 2_048,
            max_inter_stage_shader_components: 124,
            max_inter_stage_shader_variables: 31,
            max_color_attachments: 8,
            max_color_attachment_bytes_per_sample: 32,
            max_compute_workgroup_storage_size: device.maxThreadgroupMemoryLength() as u32,
            max_compute_workgroup_size: [
                thread_size.width as u32,
                thread_size.height as u32,
                thread_size.depth as u32,
            ],
            max_compute_invocations_per_workgroup: thread_size.width as u32,
            max_compute_workgroups_per_dimension: u32::MAX,
            max_immediate_data_size: 4_096,
            max_non_sampler_bindings: 96,
            max_multiview_view_count: 1,
        },
        formats: format_capabilities(bc, apple_family, device.readWriteTextureSupport(), &samples),
        timestamp_period_picoseconds: Fact::unavailable(),
    }
}

pub(crate) fn validate_device_request(
    requirements: &GraphicsRequirements,
    supported: &GraphicsCapabilities,
) -> RhiResult<()> {
    let missing = requirements.features - supported.features;
    if !missing.is_empty() {
        return Err(RhiError::RequiredFeatureMissing {
            feature: first_feature_name(missing),
        });
    }
    validate_limits(&requirements.limits, &supported.limits)?;
    if let Some(required) = requirements.formats.iter().find(|required| {
        !supported.formats.iter().any(|available| {
            available.format == required.format
                && available.allowed_usages.contains(required.required_usages)
                && available.features.contains(required.required_features)
        })
    }) {
        return Err(RhiError::DeviceRequestRejected {
            backend: BackendId::METAL,
            reason: format!(
                "texture format {:?} lacks required usages {:?} or features {:?}",
                required.format, required.required_usages, required.required_features
            ),
        });
    }
    Ok(())
}

fn first_feature_name(features: GraphicsFeatures) -> &'static str {
    let names = [
        (GraphicsFeatures::TIMESTAMP_QUERY, "TIMESTAMP_QUERY"),
        (
            GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS,
            "TIMESTAMP_QUERY_INSIDE_ENCODERS",
        ),
        (GraphicsFeatures::MULTIVIEW, "MULTIVIEW"),
        (
            GraphicsFeatures::INDIRECT_FIRST_INSTANCE,
            "INDIRECT_FIRST_INSTANCE",
        ),
        (GraphicsFeatures::MULTI_DRAW_INDIRECT, "MULTI_DRAW_INDIRECT"),
        (
            GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
            "MULTI_DRAW_INDIRECT_COUNT",
        ),
        (
            GraphicsFeatures::TEXTURE_BINDING_ARRAY,
            "TEXTURE_BINDING_ARRAY",
        ),
        (
            GraphicsFeatures::BUFFER_BINDING_ARRAY,
            "BUFFER_BINDING_ARRAY",
        ),
        (
            GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY,
            "STORAGE_RESOURCE_BINDING_ARRAY",
        ),
        (
            GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY,
            "PARTIALLY_BOUND_BINDING_ARRAY",
        ),
        (
            GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX,
            "SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX",
        ),
        (
            GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX,
            "UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX",
        ),
        (GraphicsFeatures::DEPTH_CLIP_CONTROL, "DEPTH_CLIP_CONTROL"),
        (GraphicsFeatures::IMMEDIATE_DATA, "IMMEDIATE_DATA"),
        (
            GraphicsFeatures::TEXTURE_COMPRESSION_BC,
            "TEXTURE_COMPRESSION_BC",
        ),
        (
            GraphicsFeatures::TEXTURE_COMPRESSION_ETC2,
            "TEXTURE_COMPRESSION_ETC2",
        ),
        (
            GraphicsFeatures::TEXTURE_COMPRESSION_ASTC,
            "TEXTURE_COMPRESSION_ASTC",
        ),
        (GraphicsFeatures::SHADER_F16, "SHADER_F16"),
        (GraphicsFeatures::FLOAT32_FILTERABLE, "FLOAT32_FILTERABLE"),
        (
            GraphicsFeatures::TEXTURE_FORMAT_16BIT_NORM,
            "TEXTURE_FORMAT_16BIT_NORM",
        ),
        (GraphicsFeatures::CUBE_ARRAY_TEXTURES, "CUBE_ARRAY_TEXTURES"),
        (GraphicsFeatures::COMPARISON_SAMPLERS, "COMPARISON_SAMPLERS"),
        (
            GraphicsFeatures::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
            "TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES",
        ),
        (
            GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO,
            "ADDRESS_MODE_CLAMP_TO_ZERO",
        ),
        (
            GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER,
            "ADDRESS_MODE_CLAMP_TO_BORDER",
        ),
        (
            GraphicsFeatures::DUAL_SOURCE_BLENDING,
            "DUAL_SOURCE_BLENDING",
        ),
    ];
    names
        .into_iter()
        .find_map(|(feature, name)| features.contains(feature).then_some(name))
        .unwrap_or("unknown Metal feature")
}

macro_rules! maximum_limits {
    ($required:expr, $supported:expr, $( $name:ident ),+ $(,)?) => {
        $(
            if u64::from($required.$name) > u64::from($supported.$name) {
                return Err(RhiError::LimitExceeded {
                    name: stringify!($name),
                    required: u64::from($required.$name),
                    supported: u64::from($supported.$name),
                });
            }
        )+
    };
}

fn validate_limits(
    required: &GraphicsLimitRequirements,
    supported: &GraphicsLimits,
) -> RhiResult<()> {
    maximum_limits!(
        required,
        supported,
        max_texture_dimension_1d,
        max_texture_dimension_2d,
        max_texture_dimension_3d,
        max_texture_array_layers,
        max_bind_groups,
        max_bindings_per_bind_group,
        max_binding_array_elements_per_shader_stage,
        max_binding_array_sampler_elements_per_shader_stage,
        max_sampled_textures_per_shader_stage,
        max_samplers_per_shader_stage,
        max_storage_buffers_per_shader_stage,
        max_storage_textures_per_shader_stage,
        max_uniform_buffers_per_shader_stage,
        max_dynamic_uniform_buffers_per_pipeline_layout,
        max_dynamic_storage_buffers_per_pipeline_layout,
        max_vertex_buffers,
        max_vertex_attributes,
        max_vertex_buffer_array_stride,
        max_inter_stage_shader_components,
        max_inter_stage_shader_variables,
        max_color_attachments,
        max_color_attachment_bytes_per_sample,
        max_compute_workgroup_storage_size,
        max_compute_invocations_per_workgroup,
        max_compute_workgroups_per_dimension,
        max_immediate_data_size,
        max_non_sampler_bindings,
        max_multiview_view_count,
    );
    for (name, required, supported) in [
        (
            "max_uniform_buffer_binding_size",
            required.max_uniform_buffer_binding_size,
            supported.max_uniform_buffer_binding_size,
        ),
        (
            "max_storage_buffer_binding_size",
            required.max_storage_buffer_binding_size,
            supported.max_storage_buffer_binding_size,
        ),
        (
            "max_buffer_size",
            required.max_buffer_size,
            supported.max_buffer_size,
        ),
    ] {
        if required > supported {
            return Err(RhiError::LimitExceeded {
                name,
                required,
                supported,
            });
        }
    }
    for axis in 0..3 {
        if required.max_compute_workgroup_size[axis] > supported.max_compute_workgroup_size[axis] {
            return Err(RhiError::LimitExceeded {
                name: "max_compute_workgroup_size",
                required: u64::from(required.max_compute_workgroup_size[axis]),
                supported: u64::from(supported.max_compute_workgroup_size[axis]),
            });
        }
    }
    validate_alignment_requirement(
        "min_uniform_buffer_offset_alignment",
        required.min_uniform_buffer_offset_alignment,
        supported.min_uniform_buffer_offset_alignment,
    )?;
    validate_alignment_requirement(
        "min_storage_buffer_offset_alignment",
        required.min_storage_buffer_offset_alignment,
        supported.min_storage_buffer_offset_alignment,
    )?;
    Ok(())
}

fn validate_alignment_requirement(
    name: &'static str,
    required: Option<u32>,
    supported: u32,
) -> RhiResult<()> {
    if required.is_some_and(|required| supported > required) {
        Err(RhiError::LimitExceeded {
            name,
            required: u64::from(required.expect("checked as present")),
            supported: u64::from(supported),
        })
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topology_is_not_reduced_to_two_kinds() {
        assert_eq!(
            device_class(MTLDeviceLocation::External, false, true),
            DeviceClass::External
        );
        assert_eq!(
            device_class(MTLDeviceLocation::Unspecified, false, false),
            DeviceClass::Other
        );
        assert_eq!(
            device_class(MTLDeviceLocation::BuiltIn, true, false),
            DeviceClass::Integrated
        );
        assert_eq!(
            device_class(MTLDeviceLocation::BuiltIn, false, false),
            DeviceClass::Discrete
        );
    }

    #[test]
    fn request_validation_rejects_unadvertised_features() {
        let supported = GraphicsCapabilities {
            features: GraphicsFeatures::IMMEDIATE_DATA,
            limits: GraphicsLimits::default(),
            formats: Vec::new(),
            timestamp_period_picoseconds: Fact::unavailable(),
        };
        let error = validate_device_request(
            &GraphicsRequirements {
                features: GraphicsFeatures::MULTIVIEW,
                ..GraphicsRequirements::default()
            },
            &supported,
        )
        .unwrap_err();
        assert!(matches!(
            error,
            RhiError::RequiredFeatureMissing {
                feature: "MULTIVIEW"
            }
        ));
    }
}
