//! Device gate shared by the tests that exercise a live Vulkan device.
//!
//! A loader, an advertised physical device and a logical device are facts about
//! the machine rather than code under test, so their absence skips the caller.
//! `ACACIA_REQUIRE_GPU=1` turns the same absence into a failure, so a fleet that
//! promises a Vulkan device cannot report success having tested nothing.

use std::sync::Arc;

use acacia_rhi::{AdapterInfo, GraphicsFeatures};
use ash::vk;

use super::{device::VulkanDevice, instance::VulkanInstance};

pub(super) struct LiveAdapter {
    pub(super) adapter: AdapterInfo,
    instance: Arc<VulkanInstance>,
    physical_device: vk::PhysicalDevice,
}

pub(super) fn live_instance() -> Option<VulkanInstance> {
    match VulkanInstance::new() {
        Ok(instance) => Some(instance),
        Err(error) => skip_or_fail(&error.to_rhi_error().to_string()),
    }
}

pub(super) fn live_adapter() -> Option<LiveAdapter> {
    let instance = Arc::new(live_instance()?);
    match instance.advertised_adapter(0) {
        Ok(Some((physical_device, adapter))) => Some(LiveAdapter {
            adapter,
            instance,
            physical_device,
        }),
        Ok(None) => skip_or_fail("the Vulkan instance advertises no physical device"),
        Err(error) => skip_or_fail(&error.to_rhi_error().to_string()),
    }
}

/// Every advertised adapter, for facts that differ between the hardware GPU and
/// the software adapter on one machine.
pub(super) fn live_adapters() -> Vec<LiveAdapter> {
    let instance = match VulkanInstance::new() {
        Ok(instance) => Arc::new(instance),
        Err(error) => {
            return skip_or_fail(&error.to_rhi_error().to_string()).unwrap_or_default();
        }
    };
    let mut adapters = Vec::new();
    for index in 0.. {
        match instance.advertised_adapter(index) {
            Ok(Some((physical_device, adapter))) => adapters.push(LiveAdapter {
                adapter,
                instance: Arc::clone(&instance),
                physical_device,
            }),
            Ok(None) => break,
            Err(error) => {
                return skip_or_fail(&error.to_rhi_error().to_string()).unwrap_or_default();
            }
        }
    }
    if adapters.is_empty() {
        return skip_or_fail("the Vulkan instance advertises no physical device").unwrap_or_default();
    }
    adapters
}

impl LiveAdapter {
    pub(super) fn open(self, selected_features: GraphicsFeatures) -> Option<VulkanDevice> {
        match VulkanDevice::new(self.instance, self.physical_device, self.adapter, selected_features) {
            Ok(device) => Some(device),
            Err(error) => skip_or_fail(&error.to_rhi_error().to_string()),
        }
    }
}

fn skip_or_fail<T>(reason: &str) -> Option<T> {
    assert!(
        !gpu_is_required(),
        "ACACIA_REQUIRE_GPU=1 requires a Vulkan device: {reason}"
    );
    eprintln!("skip: Vulkan device unavailable: {reason}");
    None
}

fn gpu_is_required() -> bool {
    match std::env::var_os("ACACIA_REQUIRE_GPU") {
        None => false,
        Some(value) if value == "0" => false,
        Some(value) if value == "1" => true,
        Some(value) => panic!("ACACIA_REQUIRE_GPU must be unset, '0', or '1', but was {value:?}"),
    }
}
