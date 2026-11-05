use std::ffi::CStr;

use ash::vk;

use super::{
    PlatformSurfaceExtensions, VulkanInstance, enabled_surface_extensions, minimum_api_version,
    negotiate_instance_api_version,
};

fn extension(name: &CStr) -> vk::ExtensionProperties {
    vk::ExtensionProperties::default()
        .extension_name(name)
        .expect("the Vulkan extension name fits")
}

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

#[test]
fn platform_surface_extensions_are_availability_checked_and_need_khr_surface() {
    let available = [
        extension(ash::khr::surface::NAME),
        extension(ash::khr::xcb_surface::NAME),
        extension(ash::khr::wayland_surface::NAME),
    ];
    let platform = PlatformSurfaceExtensions::from_available(&available, true);
    assert_eq!(
        enabled_surface_extensions(true, platform),
        vec![
            ash::khr::surface::NAME,
            ash::khr::xcb_surface::NAME,
            ash::khr::wayland_surface::NAME,
        ]
    );
    assert!(enabled_surface_extensions(false, platform).is_empty());
    assert!(!PlatformSurfaceExtensions::from_available(&available, false).xcb);
}
