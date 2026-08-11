use std::{ffi::c_char, sync::Arc};

use acacia_rhi::{AdapterInfo, GraphicsFeatures};
use ash::vk;

use super::{
    device_setup::{device_extensions, enabled_features, select_queue_family, EnabledFeatures},
    instance::{VulkanError, VulkanInstance},
};

pub(crate) struct VulkanDevice {
    device: ash::Device,
    adapter: AdapterInfo,
    /// The device borrows entry points from the instance, so the instance and
    /// its loader outlive it.
    _instance: Arc<VulkanInstance>,
}

impl VulkanDevice {
    pub(crate) fn new(
        instance: Arc<VulkanInstance>,
        physical_device: vk::PhysicalDevice,
        adapter: AdapterInfo,
        selected_features: GraphicsFeatures,
    ) -> Result<Self, VulkanError> {
        // SAFETY: physical_device was advertised by this live instance and the
        // returned properties contain no borrowed Vulkan-owned storage.
        let api_version = unsafe {
            instance
                .raw()
                .get_physical_device_properties(physical_device)
        }
        .api_version;
        // SAFETY: physical_device belongs to this instance and ash owns the
        // temporary output allocation used by the enumeration call.
        let extension_properties = unsafe {
            instance
                .raw()
                .enumerate_device_extension_properties(physical_device)
        }
        .map_err(|error| {
            VulkanError::from_vk("failed to enumerate Vulkan device extensions", error)
        })?;
        // SAFETY: physical_device belongs to this live instance and ash copies
        // the queue-family properties into owned Rust storage.
        let queue_properties = unsafe {
            instance
                .raw()
                .get_physical_device_queue_family_properties(physical_device)
        };
        let queue_family_index = select_queue_family(&queue_properties)?;

        let queue_priorities = [1.0_f32];
        let queue_create_info = vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family_index)
            .queue_priorities(&queue_priorities);
        let queue_create_infos = [queue_create_info];
        let EnabledFeatures {
            core,
            mut vulkan11,
            mut vulkan12,
            mut depth_clip_control,
        } = enabled_features(selected_features, api_version);
        let extension_names =
            device_extensions(selected_features, api_version, &extension_properties);
        let extension_name_ptrs: Vec<*const c_char> =
            extension_names.iter().map(|name| name.as_ptr()).collect();

        let mut create_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_create_infos)
            .enabled_extension_names(&extension_name_ptrs)
            .enabled_features(&core)
            .push_next(&mut vulkan11);
        if let Some(features) = vulkan12.as_mut() {
            create_info = create_info.push_next(features);
        }
        if let Some(features) = depth_clip_control.as_mut() {
            create_info = create_info.push_next(features);
        }

        // SAFETY: physical_device belongs to the retained instance; every
        // referenced array and feature-chain node outlives this synchronous
        // call, and no custom allocator is retained.
        let device = unsafe {
            instance
                .raw()
                .create_device(physical_device, &create_info, None)
        }
        .map_err(|error| VulkanError::from_vk("failed to create a Vulkan device", error))?;

        Ok(Self {
            device,
            adapter,
            _instance: instance,
        })
    }

    pub(crate) fn adapter(&self) -> &AdapterInfo {
        &self.adapter
    }
}

impl Drop for VulkanDevice {
    fn drop(&mut self) {
        // Vulkan requires an idle device here. Nothing can be submitted until
        // the submission commit, which must add a wait before destruction.
        // SAFETY: this wrapper owns the device and destroys it exactly once;
        // Drop runs before fields are released, so the retained instance and
        // loader remain alive for the call.
        unsafe { self.device.destroy_device(None) };
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use acacia_rhi::{BackendId, GraphicsFeatures, RhiDevice};

    use super::{VulkanDevice, VulkanInstance};

    #[test]
    fn device_wrapper_is_send_and_sync() {
        fn assert_send_and_sync<T: Send + Sync>() {}

        assert_send_and_sync::<VulkanDevice>();
    }

    // The default suite runs on machines where a Vulkan loader or physical device is absent.
    #[test]
    #[ignore]
    fn live_device_creation_uses_advertised_adapter() {
        let instance = Arc::new(VulkanInstance::new().expect("a Vulkan loader is available"));
        let Some((physical_device, adapter)) = instance
            .advertised_adapter(0)
            .expect("the Vulkan adapter query succeeds")
        else {
            return;
        };
        let device = VulkanDevice::new(
            Arc::clone(&instance),
            physical_device,
            adapter,
            GraphicsFeatures::empty(),
        )
        .expect("the Vulkan logical device is created");

        assert_eq!(RhiDevice::adapter_info(&device).backend, BackendId::VULKAN);
    }
}
