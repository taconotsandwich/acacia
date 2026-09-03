use std::sync::atomic::{AtomicU32, Ordering};

use acacia_rhi::{BackendId, GraphicsFeatures, RhiDevice};

use super::{try_release_memory_allocation, try_reserve_memory_allocation, VulkanDevice};
use crate::vulkan::live_device::live_adapter;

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

#[test]
fn live_device_creation_uses_advertised_adapter() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };

    assert_eq!(RhiDevice::adapter_info(&device).backend, BackendId::VULKAN);
}
