use std::sync::atomic::{AtomicU32, Ordering};

use acacia_rhi::{BackendId, GraphicsFeatures, RhiDevice};

use super::{VulkanDevice, try_release_sampler, try_reserve_sampler};
use crate::vulkan::live_device::live_adapter;

#[test]
fn device_wrapper_is_send_and_sync() {
    fn assert_send_and_sync<T: Send + Sync>() {}

    assert_send_and_sync::<VulkanDevice>();
}

#[test]
fn sampler_reservations_stop_at_the_native_limit() {
    let live = AtomicU32::new(0);

    assert!(try_reserve_sampler(&live, 2));
    assert!(try_reserve_sampler(&live, 2));
    assert!(!try_reserve_sampler(&live, 2));
    assert_eq!(live.load(Ordering::Acquire), 2);
    assert!(try_release_sampler(&live));
    assert!(try_reserve_sampler(&live, 2));
    assert!(try_release_sampler(&live));
    assert!(try_release_sampler(&live));
    assert!(!try_release_sampler(&live));
}

#[test]
fn live_device_creation_uses_advertised_adapter() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };

    assert_eq!(RhiDevice::adapter_info(&device).backend, BackendId::VULKAN);
}

#[test]
fn pipeline_cache_header_encodes_the_vulkan_version_one_wire_format() {
    let properties = ash::vk::PhysicalDeviceProperties {
        vendor_id: 0x01020304,
        device_id: 0x05060708,
        pipeline_cache_uuid: [56; 16],
        ..Default::default()
    };
    let bytes = crate::vulkan::pipeline_cache::header(&properties);
    assert_eq!(bytes.len(), 32);
    assert_eq!(
        &bytes[..16],
        &[32, 0, 0, 0, 1, 0, 0, 0, 4, 3, 2, 1, 8, 7, 6, 5],
        "Vulkan requires little-endian fields with no C struct padding"
    );
    assert_eq!(&bytes[16..], &[56; 16]);
}
