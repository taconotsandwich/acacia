use acacia_rhi::{BackendId, RhiError};
use ash::{vk, Entry};

use super::features::has_extension;

const MINIMUM_API_VERSION: u32 = vk::API_VERSION_1_1;
const MAXIMUM_API_VERSION: u32 = vk::API_VERSION_1_2;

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
    api_version: u32,
    surface_extension_enabled: bool,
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

        // SAFETY: entry owns the loader for the duration of the query, and ash
        // writes the version into its own temporary output storage.
        let loader_api_version =
            unsafe { entry.try_enumerate_instance_version() }.map_err(|error| {
                VulkanError::from_vk("failed to enumerate the Vulkan loader API version", error)
            })?;
        let api_version = negotiate_instance_api_version(loader_api_version)?;

        // SAFETY: entry owns the loader for the duration of the query, no layer
        // name pointer is supplied, and ash returns the properties in owned storage.
        let available_extensions = unsafe { entry.enumerate_instance_extension_properties(None) }
            .map_err(|error| {
            VulkanError::from_vk("failed to enumerate Vulkan instance extensions", error)
        })?;
        let surface_extension_enabled =
            has_extension(&available_extensions, ash::khr::surface::NAME);

        // Shader artifacts target Vulkan 1.1 and SPIR-V 1.3. Vulkan 1.1 is the
        // minimum, not an exact instance version, so newer loaders can expose 1.2.
        let application_info = vk::ApplicationInfo::default().api_version(api_version);
        let extension_names = if surface_extension_enabled {
            vec![ash::khr::surface::NAME.as_ptr()]
        } else {
            Vec::new()
        };
        let layer_names = [];
        let create_info = vk::InstanceCreateInfo::default()
            .application_info(&application_info)
            .enabled_extension_names(&extension_names)
            .enabled_layer_names(&layer_names);

        // SAFETY: create_info and its name arrays remain alive for the call,
        // its pNext chain is empty, and no custom allocator is retained.
        let instance = unsafe { entry.create_instance(&create_info, None) }
            .map_err(|error| VulkanError::from_vk("failed to create a Vulkan instance", error))?;

        Ok(Self {
            instance,
            api_version,
            surface_extension_enabled,
            _entry: entry,
        })
    }

    pub(super) fn raw(&self) -> &ash::Instance {
        &self.instance
    }

    pub(super) const fn effective_api_version(&self, physical_api_version: u32) -> u32 {
        minimum_api_version(self.api_version, physical_api_version)
    }

    pub(super) const fn surface_extension_enabled(&self) -> bool {
        self.surface_extension_enabled
    }
}

fn negotiate_instance_api_version(loader_api_version: Option<u32>) -> Result<u32, VulkanError> {
    let loader_api_version = loader_api_version.unwrap_or(vk::API_VERSION_1_0);
    if loader_api_version < MINIMUM_API_VERSION {
        return Err(VulkanError::new(
            "VULKAN_API_VERSION_UNSUPPORTED",
            format!(
                "Vulkan loader API {}.{}.{} is below the required Vulkan 1.1 minimum",
                vk::api_version_major(loader_api_version),
                vk::api_version_minor(loader_api_version),
                vk::api_version_patch(loader_api_version),
            ),
        ));
    }

    Ok(minimum_api_version(loader_api_version, MAXIMUM_API_VERSION))
}

const fn minimum_api_version(left: u32, right: u32) -> u32 {
    if left < right {
        left
    } else {
        right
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
    use ash::vk;

    use super::{minimum_api_version, negotiate_instance_api_version, VulkanInstance};

    #[test]
    fn instance_wrapper_is_send_and_sync() {
        fn assert_send_and_sync<T: Send + Sync>() {}

        assert_send_and_sync::<VulkanInstance>();
    }

    #[test]
    fn instance_api_negotiation_rejects_vulkan10_and_caps_newer_loaders() {
        assert!(negotiate_instance_api_version(None).is_err());
        assert!(negotiate_instance_api_version(Some(vk::API_VERSION_1_0)).is_err());
        assert_eq!(
            negotiate_instance_api_version(Some(vk::API_VERSION_1_1)),
            Ok(vk::API_VERSION_1_1)
        );
        assert_eq!(
            negotiate_instance_api_version(Some(vk::API_VERSION_1_3)),
            Ok(vk::API_VERSION_1_2)
        );
    }

    #[test]
    fn effective_device_api_is_bounded_by_instance_and_physical_versions() {
        assert_eq!(
            minimum_api_version(vk::API_VERSION_1_1, vk::API_VERSION_1_2),
            vk::API_VERSION_1_1
        );
        assert_eq!(
            minimum_api_version(vk::API_VERSION_1_2, vk::API_VERSION_1_1),
            vk::API_VERSION_1_1
        );
    }
}
