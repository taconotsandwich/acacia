use acacia_rhi::{
    AdapterInfo, AddressSpace, BackendId, DeviceClass, Fact, GraphicsCapabilities,
    GraphicsFeatures, MemoryHeapInfo, MemoryPropertyFlags, PhysicalDeviceId, PowerClass,
    QueueCapabilities, QueueInfo,
};
use ash::vk;

use super::{
    device_setup::select_queue_family,
    features::{
        dynamic_rendering_available, graphics_features, has_extension,
        separate_depth_stencil_layouts_available, FeatureFacts,
    },
    formats::{probe_format_capabilities, required_compression_feature, FormatProbeOptions},
    instance::{VulkanError, VulkanInstance},
    limits::{graphics_limits, timestamp_period_picoseconds},
};

impl VulkanInstance {
    pub(crate) fn enumerate_adapters(&self) -> Result<Vec<AdapterInfo>, VulkanError> {
        self.advertised_physical_devices()?
            .into_iter()
            .enumerate()
            .map(|(index, physical_device)| {
                let index = u32::try_from(index).map_err(|_| {
                    VulkanError::new(
                        "ADAPTER_INDEX_OVERFLOW",
                        "Vulkan exposed more than u32::MAX advertised physical devices",
                    )
                })?;
                self.adapter_info(physical_device, index)
            })
            .collect()
    }

    pub(crate) fn advertised_adapter(
        &self,
        adapter_index: u32,
    ) -> Result<Option<(vk::PhysicalDevice, AdapterInfo)>, VulkanError> {
        let Ok(index) = usize::try_from(adapter_index) else {
            return Ok(None);
        };
        let Some(physical_device) = self.advertised_physical_devices()?.into_iter().nth(index)
        else {
            return Ok(None);
        };
        let info = self.adapter_info(physical_device, adapter_index)?;

        Ok(Some((physical_device, info)))
    }

    pub(crate) fn advertised_physical_devices(
        &self,
    ) -> Result<Vec<vk::PhysicalDevice>, VulkanError> {
        // SAFETY: the instance is alive for the call and ash owns the returned
        // handle storage; physical-device handles remain owned by the instance.
        let physical_devices =
            unsafe { self.raw().enumerate_physical_devices() }.map_err(|error| {
                VulkanError::from_vk("failed to enumerate Vulkan physical devices", error)
            })?;

        let mut advertised = Vec::new();
        for physical_device in physical_devices {
            // SAFETY: each handle came from this live instance and the output is returned by value
            // without retaining pointers.
            let properties = unsafe { self.raw().get_physical_device_properties(physical_device) };
            let api_version = self.effective_api_version(properties.api_version);
            if api_version < vk::API_VERSION_1_1 {
                continue;
            }
            // SAFETY: physical_device belongs to this instance and ash owns the temporary output
            // allocation used by the enumeration call.
            let extensions = unsafe {
                self.raw()
                    .enumerate_device_extension_properties(physical_device)
            }
            .map_err(|error| {
                VulkanError::from_vk("failed to enumerate Vulkan device extensions", error)
            })?;
            if !dynamic_rendering_available(api_version, &extensions)
                || !separate_depth_stencil_layouts_available(api_version, &extensions)
            {
                continue;
            }
            let mut dynamic_rendering = vk::PhysicalDeviceDynamicRenderingFeatures::default();
            let mut separate_depth_stencil_layouts =
                vk::PhysicalDeviceSeparateDepthStencilLayoutsFeatures::default();
            let mut query = vk::PhysicalDeviceFeatures2::default()
                .push_next(&mut dynamic_rendering)
                .push_next(&mut separate_depth_stencil_layouts);
            // SAFETY: the feature node is available through the effective core version or the
            // extension checked above and remains borrowed for this synchronous query.
            unsafe {
                self.raw()
                    .get_physical_device_features2(physical_device, &mut query)
            };
            if dynamic_rendering.dynamic_rendering != vk::FALSE
                && separate_depth_stencil_layouts.separate_depth_stencil_layouts != vk::FALSE
            {
                advertised.push(physical_device);
            }
        }
        Ok(advertised)
    }

    fn adapter_info(
        &self,
        physical_device: vk::PhysicalDevice,
        index: u32,
    ) -> Result<AdapterInfo, VulkanError> {
        // SAFETY: physical_device was enumerated from this live instance and
        // the returned properties contain no borrowed Vulkan-owned storage.
        let properties = unsafe { self.raw().get_physical_device_properties(physical_device) };
        // SAFETY: physical_device belongs to this instance and ash owns the
        // temporary output allocation used by the enumeration call.
        let extension_properties = unsafe {
            self.raw()
                .enumerate_device_extension_properties(physical_device)
        }
        .map_err(|error| {
            VulkanError::from_vk("failed to enumerate Vulkan device extensions", error)
        })?;
        let api_version = self.effective_api_version(properties.api_version);
        let supports_vulkan12 = api_version >= vk::API_VERSION_1_2;

        let mut id_properties = vk::PhysicalDeviceIDProperties::default();
        let mut multiview_properties = vk::PhysicalDeviceMultiviewProperties::default();
        let mut vulkan12_properties =
            supports_vulkan12.then(vk::PhysicalDeviceVulkan12Properties::default);
        let mut driver_properties =
            supports_vulkan12.then(vk::PhysicalDeviceDriverProperties::default);
        {
            let mut query = vk::PhysicalDeviceProperties2::default()
                .push_next(&mut id_properties)
                .push_next(&mut multiview_properties);
            if let Some(properties) = vulkan12_properties.as_mut() {
                query = query.push_next(properties);
            }
            if let Some(properties) = driver_properties.as_mut() {
                query = query.push_next(properties);
            }
            // SAFETY: every pNext node is initialized, valid for this query,
            // and remains mutably borrowed until the synchronous call returns.
            unsafe {
                self.raw()
                    .get_physical_device_properties2(physical_device, &mut query)
            };
        }

        let mut storage16_features = vk::PhysicalDevice16BitStorageFeatures::default();
        let mut multiview_features = vk::PhysicalDeviceMultiviewFeatures::default();
        let mut vulkan12_features =
            supports_vulkan12.then(vk::PhysicalDeviceVulkan12Features::default);
        let core_features = {
            let mut query = vk::PhysicalDeviceFeatures2::default()
                .push_next(&mut storage16_features)
                .push_next(&mut multiview_features);
            if let Some(features) = vulkan12_features.as_mut() {
                query = query.push_next(features);
            }
            // SAFETY: the feature chain contains only initialized structures
            // supported by the physical device's advertised API version.
            unsafe {
                self.raw()
                    .get_physical_device_features2(physical_device, &mut query)
            };
            query.features
        };

        let has_memory_budget = has_extension(&extension_properties, ash::ext::memory_budget::NAME);
        let mut memory_budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
        let memory_properties = {
            let mut query = vk::PhysicalDeviceMemoryProperties2::default();
            if has_memory_budget {
                query = query.push_next(&mut memory_budget);
            }
            // SAFETY: the output chain is initialized and physical_device is a
            // valid handle obtained from this instance.
            unsafe {
                self.raw()
                    .get_physical_device_memory_properties2(physical_device, &mut query)
            };
            query.memory_properties
        };

        let format_options = FormatProbeOptions {
            texture_compression_bc: core_features.texture_compression_bc != vk::FALSE,
            texture_compression_etc2: core_features.texture_compression_etc2 != vk::FALSE,
            texture_compression_astc_ldr: core_features.texture_compression_astc_ldr != vk::FALSE,
            depth_stencil_resolve: supports_vulkan12,
        };
        let format_probe =
            probe_format_capabilities(format_options, &properties.limits, |format| {
                // SAFETY: physical_device belongs to this live instance and
                // format is an ordinary Vulkan enum value with by-value output.
                unsafe {
                    self.raw()
                        .get_physical_device_format_properties(physical_device, format)
                }
            });
        let mut translated_features = graphics_features(&FeatureFacts {
            api_version,
            features: core_features,
            storage16_features,
            multiview_features,
            vulkan12_features,
            limits: properties.limits,
            extension_properties: &extension_properties,
            float32_filterable: format_probe.float32_filterable,
            texture_format_16bit_norm: format_probe.texture_format_16bit_norm,
        });
        let translated_limits = graphics_limits(
            properties.limits,
            multiview_properties,
            vulkan12_properties,
            multiview_features.multiview != vk::FALSE,
        );
        // SAFETY: physical_device belongs to this live instance and ash copies
        // the queue-family properties into owned Rust storage.
        let queue_properties = unsafe {
            self.raw()
                .get_physical_device_queue_family_properties(physical_device)
        };
        let timestamp_period = timestamp_period_picoseconds(properties.limits);
        let timestamp_available = translated_features.contains(GraphicsFeatures::TIMESTAMP_QUERY)
            && timestamp_period.value().is_some_and(|period| *period > 0)
            && select_queue_family(&queue_properties)
                .ok()
                .and_then(|index| queue_properties.get(index as usize))
                .is_some_and(|queue| queue.timestamp_valid_bits > 0);
        if !timestamp_available {
            translated_features.remove(
                GraphicsFeatures::TIMESTAMP_QUERY
                    | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS,
            );
        }
        let timestamp_period = if timestamp_available {
            timestamp_period
        } else {
            Fact::unavailable()
        };

        Ok(AdapterInfo {
            backend: BackendId::VULKAN,
            backend_adapter_index: index,
            name: device_name(properties),
            vendor_id: Some(properties.vendor_id),
            device_id: Some(properties.device_id),
            driver: Some(driver_description(
                properties.driver_version,
                properties.api_version,
                driver_properties.as_ref(),
            )),
            physical_device_id: Some(PhysicalDeviceId::Uuid(id_properties.device_uuid)),
            device_class: device_class(properties.device_type),
            address_space: Fact::inferred(address_space(
                device_class(properties.device_type),
                &memory_properties,
            )),
            power_class: Fact::inferred(power_class(device_class(properties.device_type))),
            removable: Fact::unavailable(),
            headless: Fact::unavailable(),
            queues: queue_infos(&queue_properties),
            memory_heaps: memory_heaps(
                &memory_properties,
                has_memory_budget.then_some(&memory_budget),
            ),
            capabilities: GraphicsCapabilities {
                features: translated_features,
                limits: translated_limits,
                formats: format_probe.capabilities,
                timestamp_period_picoseconds: timestamp_period,
            },
        })
    }
}

pub(crate) fn project_adapter_info(
    mut adapter: AdapterInfo,
    selected: GraphicsFeatures,
) -> AdapterInfo {
    let unconditional = GraphicsFeatures::TIMESTAMP_QUERY
        | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS
        | GraphicsFeatures::IMMEDIATE_DATA
        | GraphicsFeatures::FLOAT32_FILTERABLE
        | GraphicsFeatures::TEXTURE_FORMAT_16BIT_NORM
        | GraphicsFeatures::COMPARISON_SAMPLERS
        | GraphicsFeatures::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        | GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO
        | GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER;
    let enabled = adapter.capabilities.features & (selected | unconditional);

    adapter.capabilities.formats.retain(|capability| {
        required_compression_feature(capability.format)
            .is_none_or(|required| enabled.contains(required))
    });
    adapter.capabilities.features = enabled;
    adapter
}

fn device_name(properties: vk::PhysicalDeviceProperties) -> String {
    properties.device_name_as_c_str().map_or_else(
        |_| "Invalid Vulkan device name".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn driver_description(
    driver_version: u32,
    api_version: u32,
    properties: Option<&vk::PhysicalDeviceDriverProperties<'_>>,
) -> String {
    if let Some(properties) = properties {
        let name = properties
            .driver_name_as_c_str()
            .ok()
            .map(|value| value.to_string_lossy())
            .filter(|value| !value.is_empty());
        let info = properties
            .driver_info_as_c_str()
            .ok()
            .map(|value| value.to_string_lossy())
            .filter(|value| !value.is_empty());
        match (name, info) {
            (Some(name), Some(info)) => return format!("{name}: {info}"),
            (Some(name), None) => return name.into_owned(),
            (None, Some(info)) => return info.into_owned(),
            (None, None) => {}
        }
    }

    format!(
        "Vulkan driver {driver_version:#010x}, API {}.{}.{}",
        vk::api_version_major(api_version),
        vk::api_version_minor(api_version),
        vk::api_version_patch(api_version),
    )
}

pub(crate) fn device_class(device_type: vk::PhysicalDeviceType) -> DeviceClass {
    match device_type {
        vk::PhysicalDeviceType::INTEGRATED_GPU => DeviceClass::Integrated,
        vk::PhysicalDeviceType::DISCRETE_GPU => DeviceClass::Discrete,
        vk::PhysicalDeviceType::VIRTUAL_GPU => DeviceClass::Virtual,
        vk::PhysicalDeviceType::CPU => DeviceClass::Software,
        vk::PhysicalDeviceType::OTHER => DeviceClass::Other,
        _ => DeviceClass::Unknown,
    }
}

fn power_class(device_class: DeviceClass) -> PowerClass {
    match device_class {
        DeviceClass::Integrated => PowerClass::Efficiency,
        DeviceClass::Discrete => PowerClass::Performance,
        DeviceClass::Software | DeviceClass::Virtual => PowerClass::Unknown,
        DeviceClass::External | DeviceClass::Other | DeviceClass::Unknown => PowerClass::Balanced,
    }
}

pub(crate) fn address_space(
    device_class: DeviceClass,
    properties: &vk::PhysicalDeviceMemoryProperties,
) -> AddressSpace {
    let mut device_local_heaps = 0usize;
    let mut host_visible_device_local_heaps = 0usize;

    for (heap_index, heap) in properties.memory_heaps_as_slice().iter().enumerate() {
        if !heap.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL) {
            continue;
        }
        device_local_heaps += 1;
        let unified = properties
            .memory_types_as_slice()
            .iter()
            .any(|memory_type| {
                memory_type.heap_index as usize == heap_index
                    && memory_type.property_flags.contains(
                        vk::MemoryPropertyFlags::DEVICE_LOCAL
                            | vk::MemoryPropertyFlags::HOST_VISIBLE,
                    )
            });
        host_visible_device_local_heaps += usize::from(unified);
    }

    match (device_local_heaps, host_visible_device_local_heaps) {
        (0, _) => AddressSpace::Unknown,
        // A discrete card's memory is its own even when the host can map all of
        // it through a resizable BAR: host access still crosses the bus.
        _ if device_class == DeviceClass::Discrete => AddressSpace::Separate,
        (local, visible) if local == visible => AddressSpace::Unified,
        (_, 0) => AddressSpace::Separate,
        _ => AddressSpace::Mixed,
    }
}

fn queue_infos(properties: &[vk::QueueFamilyProperties]) -> Vec<QueueInfo> {
    properties
        .iter()
        .enumerate()
        .map(|(family_index, family)| {
            let mut capabilities = QueueCapabilities::empty();
            if family.queue_flags.contains(vk::QueueFlags::GRAPHICS) {
                capabilities |= QueueCapabilities::GRAPHICS;
            }
            if family.queue_flags.contains(vk::QueueFlags::COMPUTE) {
                capabilities |= QueueCapabilities::COMPUTE;
            }
            if family.queue_flags.contains(vk::QueueFlags::TRANSFER)
                || family
                    .queue_flags
                    .intersects(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE)
            {
                capabilities |= QueueCapabilities::TRANSFER;
            }
            // Presentation is a per-surface query; the surface implementation
            // adds PRESENT after it has a concrete surface to test.
            QueueInfo {
                family_index: family_index as u32,
                queue_count: family.queue_count,
                capabilities,
            }
        })
        .collect()
}

pub(crate) fn memory_heaps(
    properties: &vk::PhysicalDeviceMemoryProperties,
    budget: Option<&vk::PhysicalDeviceMemoryBudgetPropertiesEXT<'_>>,
) -> Vec<MemoryHeapInfo> {
    // The RHI merges heap budgets with memory-type properties; unioning the
    // matching types onto each heap is the honest projection of that model.
    properties
        .memory_heaps_as_slice()
        .iter()
        .enumerate()
        .map(|(index, heap)| {
            let mut translated = if heap.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL) {
                MemoryPropertyFlags::DEVICE_LOCAL
            } else {
                MemoryPropertyFlags::empty()
            };
            for memory_type in properties
                .memory_types_as_slice()
                .iter()
                .filter(|memory_type| memory_type.heap_index as usize == index)
            {
                translated |= translate_memory_properties(memory_type.property_flags);
            }
            MemoryHeapInfo {
                index: index as u32,
                properties: translated,
                budget_bytes: budget.map_or_else(
                    || Fact::inferred(heap.size),
                    |budget| Fact::estimated(budget.heap_budget[index]),
                ),
                used_bytes: budget.map_or_else(Fact::unavailable, |budget| {
                    Fact::estimated(budget.heap_usage[index])
                }),
            }
        })
        .collect()
}

fn translate_memory_properties(flags: vk::MemoryPropertyFlags) -> MemoryPropertyFlags {
    let mut translated = MemoryPropertyFlags::empty();
    for (vulkan, rhi) in [
        (
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
            MemoryPropertyFlags::DEVICE_LOCAL,
        ),
        (
            vk::MemoryPropertyFlags::HOST_VISIBLE,
            MemoryPropertyFlags::HOST_VISIBLE,
        ),
        (
            vk::MemoryPropertyFlags::HOST_COHERENT,
            MemoryPropertyFlags::HOST_COHERENT,
        ),
        (
            vk::MemoryPropertyFlags::HOST_CACHED,
            MemoryPropertyFlags::HOST_CACHED,
        ),
        (
            vk::MemoryPropertyFlags::LAZILY_ALLOCATED,
            MemoryPropertyFlags::LAZILY_ALLOCATED,
        ),
    ] {
        if flags.contains(vulkan) {
            translated |= rhi;
        }
    }
    translated
}

#[cfg(test)]
#[path = "../tests/vulkan/adapter/mod.rs"]
mod tests;
