use acacia_rhi::{BackendId, RhiError};
use ash::{vk, Entry};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VulkanError {
    code: String,
    message: String,
}

impl VulkanError {
    pub(crate) fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    pub(crate) fn from_vk(operation: &'static str, error: vk::Result) -> Self {
        Self::new(format!("{error:?}"), format!("{operation}: {error}"))
    }

    pub(crate) fn to_rhi_error(&self) -> RhiError {
        RhiError::Backend {
            backend: BackendId::VULKAN,
            code: self.code.clone(),
            message: self.message.clone(),
        }
    }
}

pub(crate) struct VulkanInstance {
    instance: ash::Instance,
    _entry: Entry,
}

impl VulkanInstance {
    pub(crate) fn new() -> Result<Self, VulkanError> {
        // SAFETY: the returned Entry owns the loader library and this wrapper
        // retains it until after every instance function pointer is discarded.
        let entry = unsafe { Entry::load() }.map_err(|error| {
            VulkanError::new(
                "VULKAN_LOADER_UNAVAILABLE",
                format!("failed to load the Vulkan loader: {error}"),
            )
        })?;

        // This must match VulkanTarget { api_version: [1, 1, 0],
        // spirv_version: [1, 3] } in the shader ABI.
        let application_info = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
        let extension_names = [];
        let layer_names = [];
        let create_info = vk::InstanceCreateInfo::default()
            .application_info(&application_info)
            .enabled_extension_names(&extension_names)
            .enabled_layer_names(&layer_names);

        // SAFETY: create_info and its empty name arrays remain alive for the
        // call, its pNext chain is empty, and no custom allocator is retained.
        let instance = unsafe { entry.create_instance(&create_info, None) }
            .map_err(|error| VulkanError::from_vk("failed to create a Vulkan instance", error))?;

        Ok(Self {
            instance,
            _entry: entry,
        })
    }

    pub(super) fn raw(&self) -> &ash::Instance {
        &self.instance
    }
}

impl Drop for VulkanInstance {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns the instance, destroys it exactly once
        // after all queries finish, and uses the allocator supplied at creation.
        unsafe { self.instance.destroy_instance(None) };
    }
}

#[cfg(test)]
mod tests {
    use super::VulkanInstance;

    #[test]
    fn instance_wrapper_is_send_and_sync() {
        fn assert_send_and_sync<T: Send + Sync>() {}

        assert_send_and_sync::<VulkanInstance>();
    }
}
