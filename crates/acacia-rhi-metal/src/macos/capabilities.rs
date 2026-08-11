use acacia_rhi::{
    AdapterInfo, AddressSpace, BackendId, DeviceClass, Fact, GraphicsCapabilities,
    GraphicsFeatures, GraphicsLimits, MemoryHeapInfo, MemoryPropertyFlags, PowerClass,
    QueueCapabilities, QueueInfo,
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
    let float32_filterable = device.supports32BitFloatFiltering();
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
    if float32_filterable {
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
        formats: format_capabilities(
            bc,
            apple_family,
            float32_filterable,
            device.readWriteTextureSupport(),
            &samples,
        ),
        timestamp_period_picoseconds: Fact::unavailable(),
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
}
