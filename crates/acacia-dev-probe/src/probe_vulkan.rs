use super::{Failure, HostGpu};
use acacia_vulkan_host::{
    AV1_DECODE_EXTENSIONS, has_av1_video_decode_queue, has_extension,
    is_unsupported_video_profile_result, query_av1_video_capabilities,
    video_queue_dependencies_available,
};
use ash::vk;

struct Instance {
    entry: ash::Entry,
    raw: ash::Instance,
}
impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: all logical devices are destroyed before the owning instance.
        unsafe { self.raw.destroy_instance(None) };
    }
}

pub(super) fn probe(adapter: &str) -> Result<HostGpu, Failure> {
    // SAFETY: the Vulkan loader is retained until its instance is destroyed.
    let entry =
        unsafe { ash::Entry::load() }.map_err(|e| Failure::new("backend-unavailable", e))?;
    // SAFETY: querying the loader version requires no instance.
    let version = unsafe { entry.try_enumerate_instance_version() }
        .map_err(|e| Failure::new("backend-unavailable", e))?
        .unwrap_or(vk::API_VERSION_1_0)
        .min(vk::API_VERSION_1_3);
    if version < vk::API_VERSION_1_1 {
        return Err(Failure::new(
            "backend-unavailable",
            "Vulkan 1.1 is required",
        ));
    }
    let app = vk::ApplicationInfo::default().api_version(version);
    let info = vk::InstanceCreateInfo::default().application_info(&app);
    // SAFETY: the creation structures remain borrowed for the call.
    let raw = unsafe { entry.create_instance(&info, None) }
        .map_err(|e| Failure::new("backend-unavailable", e))?;
    let instance = Instance { entry, raw };
    // SAFETY: the instance is live and owns all returned physical devices.
    let devices = unsafe { instance.raw.enumerate_physical_devices() }
        .map_err(|e| Failure::new("adapter-enumeration-failed", e))?;
    let mut candidates = Vec::new();
    for physical in devices {
        // SAFETY: the physical device belongs to this live instance.
        let properties = unsafe { instance.raw.get_physical_device_properties(physical) };
        let class = match properties.device_type {
            vk::PhysicalDeviceType::CPU => "Software",
            vk::PhysicalDeviceType::DISCRETE_GPU => "Discrete",
            vk::PhysicalDeviceType::INTEGRATED_GPU => "Integrated",
            vk::PhysicalDeviceType::VIRTUAL_GPU => "Virtual",
            _ => "Other",
        };
        if (adapter == "hardware" && class == "Software")
            || (adapter == "software" && class != "Software")
        {
            continue;
        }
        candidates.push((physical, properties, class));
    }
    candidates.sort_by_key(|(_, _, class)| match *class {
        "Discrete" => 0,
        "Integrated" => 1,
        "Virtual" => 2,
        "Software" => 4,
        _ => 3,
    });
    let mut failure = None;
    for (physical, properties, class) in candidates {
        match inspect(&instance, physical, properties, class, version) {
            Ok(Some(gpu)) => return Ok(gpu),
            Ok(None) => {}
            Err(error) => failure = Some(error),
        }
    }
    Err(failure.unwrap_or_else(|| {
        Failure::new(
            "adapter-unavailable",
            format!("no {adapter} Vulkan graphics adapter"),
        )
    }))
}

fn inspect(
    instance: &Instance,
    physical: vk::PhysicalDevice,
    properties: vk::PhysicalDeviceProperties,
    class: &'static str,
    version: u32,
) -> Result<Option<HostGpu>, Failure> {
    let api = version.min(properties.api_version);
    if api < vk::API_VERSION_1_1 {
        return Ok(None);
    }
    // SAFETY: every query uses the physical device of this live instance.
    let extensions = unsafe { instance.raw.enumerate_device_extension_properties(physical) }
        .map_err(|e| Failure::new("adapter-enumeration-failed", e))?;
    let dynamic =
        api >= vk::API_VERSION_1_3 || has_extension(&extensions, ash::khr::dynamic_rendering::NAME);
    let separate = api >= vk::API_VERSION_1_2
        || has_extension(&extensions, ash::khr::separate_depth_stencil_layouts::NAME);
    if !dynamic || !separate {
        return Ok(None);
    }
    let mut rendering = vk::PhysicalDeviceDynamicRenderingFeatures::default();
    let mut layouts = vk::PhysicalDeviceSeparateDepthStencilLayoutsFeatures::default();
    let mut indexing = vk::PhysicalDeviceVulkan12Features::default();
    let mut features = vk::PhysicalDeviceFeatures2::default()
        .push_next(&mut rendering)
        .push_next(&mut layouts);
    if api >= vk::API_VERSION_1_2 {
        features = features.push_next(&mut indexing);
    }
    // SAFETY: feature nodes are available through the version or checked extensions.
    unsafe {
        instance
            .raw
            .get_physical_device_features2(physical, &mut features)
    };
    let core = features.features;
    if rendering.dynamic_rendering == 0 || layouts.separate_depth_stencil_layouts == 0 {
        return Ok(None);
    }
    // SAFETY: physical belongs to the live instance.
    let queues = unsafe {
        instance
            .raw
            .get_physical_device_queue_family_properties(physical)
    };
    let Some(queue) = queues
        .iter()
        .position(|q| q.queue_count > 0 && q.queue_flags.contains(vk::QueueFlags::GRAPHICS))
    else {
        return Ok(None);
    };
    let priorities = [1.0];
    let queue_info = [vk::DeviceQueueCreateInfo::default()
        .queue_family_index(queue as u32)
        .queue_priorities(&priorities)];
    let create = vk::DeviceCreateInfo::default().queue_create_infos(&queue_info);
    // SAFETY: the queue is advertised by this physical device and inputs outlive the call.
    let device = unsafe { instance.raw.create_device(physical, &create, None) }
        .map_err(|e| Failure::new("device-request-failed", e))?;
    // SAFETY: this device has no submitted work or dependent objects.
    unsafe { device.destroy_device(None) };
    let bindless = bindless_support(&core, &indexing);
    let arrays = if indexing.runtime_descriptor_array != 0 {
        properties.limits.max_per_stage_descriptor_sampled_images
    } else {
        0
    };
    let mut sync = vk::PhysicalDeviceSynchronization2Features::default();
    let sync_available = video_queue_dependencies_available(
        api,
        has_extension(&extensions, ash::khr::synchronization2::NAME),
    );
    if sync_available {
        let mut query = vk::PhysicalDeviceFeatures2::default().push_next(&mut sync);
        // SAFETY: synchronization2 is available through the API or checked extension.
        unsafe {
            instance
                .raw
                .get_physical_device_features2(physical, &mut query)
        };
    }
    // SAFETY: physical belongs to this live Vulkan 1.1 instance.
    let av1 = if !sync_available
        || sync.synchronization2 == 0
        || AV1_DECODE_EXTENSIONS
            .iter()
            .any(|extension| !has_extension(&extensions, extension))
        // SAFETY: the physical device belongs to this live Vulkan 1.1 instance.
        || !unsafe { has_av1_video_decode_queue(&instance.raw, physical) }
    {
        Ok(false)
    } else {
        // SAFETY: loader, instance and physical device remain live throughout the query.
        match unsafe { query_av1_video_capabilities(&instance.entry, &instance.raw, physical) } {
            Ok(_) => Ok(true),
            Err(e)
                if e == vk::Result::ERROR_EXTENSION_NOT_PRESENT
                    || is_unsupported_video_profile_result(e) =>
            {
                Ok(false)
            }
            Err(e) => Err(Failure::new("initialization-failed", e)),
        }
    };
    let name = properties
        .device_name_as_c_str()
        .map_err(|e| Failure::new("adapter-enumeration-failed", e))?
        .to_string_lossy()
        .into_owned();
    Ok(Some(HostGpu {
        name,
        driver: properties.driver_version.to_string(),
        class,
        backend: "Vulkan",
        bindless,
        arrays,
        av1,
    }))
}

fn bindless_support(
    core: &vk::PhysicalDeviceFeatures,
    indexing: &vk::PhysicalDeviceVulkan12Features<'_>,
) -> bool {
    core.shader_sampled_image_array_dynamic_indexing != 0
        && core.shader_storage_buffer_array_dynamic_indexing != 0
        && indexing.runtime_descriptor_array != 0
        && indexing.descriptor_binding_partially_bound != 0
        && indexing.shader_sampled_image_array_non_uniform_indexing != 0
        && indexing.shader_storage_buffer_array_non_uniform_indexing != 0
}

#[cfg(test)]
#[path = "tests/probe/vulkan.rs"]
mod tests;
