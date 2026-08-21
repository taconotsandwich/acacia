use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc,
};

use acacia_rhi::{BackendId, GraphicsFeatures, RhiDevice};

use super::{
    try_release_memory_allocation, try_reserve_memory_allocation, VulkanDevice, VulkanInstance,
};

#[test]
fn device_wrapper_is_send_and_sync() {
    fn assert_send_and_sync<T: Send + Sync>() {}

    assert_send_and_sync::<VulkanDevice>();
}

#[test]
fn memory_allocation_reservations_stop_at_the_native_limit() {
    let live = AtomicU32::new(0);

    assert!(try_reserve_memory_allocation(&live, 2));
    assert!(try_reserve_memory_allocation(&live, 2));
    assert!(!try_reserve_memory_allocation(&live, 2));
    assert_eq!(live.load(Ordering::Acquire), 2);
    assert!(try_release_memory_allocation(&live));
    assert!(try_reserve_memory_allocation(&live, 2));
    assert!(try_release_memory_allocation(&live));
    assert!(try_release_memory_allocation(&live));
    assert!(!try_release_memory_allocation(&live));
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
