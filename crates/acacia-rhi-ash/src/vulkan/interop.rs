//! Narrow access to the Vulkan handles an ash RHI device owns.

use std::{any::Any, ffi::CStr, sync::Arc};

use acacia_rhi::{RhiDevice, TextureHandle};
use acacia_vulkan_host::{Av1DecodeCapabilities, query_av1_video_capabilities};
use ash::vk;

use super::{
    device::{VulkanDevice, lock},
    video_decode_queue::VideoDecodeQueue,
    video_sync::VideoFrameSync,
};

/// Borrowed Vulkan handles backed by an owned reference to an ash RHI device.
///
/// The ash wrappers in this value do not own their Vulkan handles. The private
/// RHI owner keeps the instance and logical device alive, and callers must
/// never destroy the instance, logical device, physical device, or queue
/// returned by this type. Resources a caller creates itself remain that
/// caller's ownership and must be destroyed before the last clone drops.
#[derive(Clone)]
pub struct VulkanInterop {
    owner: Arc<dyn RhiDevice>,
    entry: ash::Entry,
    instance: ash::Instance,
    device: ash::Device,
    physical_device: vk::PhysicalDevice,
    api_version: u32,
    render_queue: (u32, vk::Queue),
    video_decode: Option<(VideoDecodeQueue, vk::Queue)>,
    enabled_extensions: Arc<[&'static CStr]>,
}

impl VulkanInterop {
    /// Extracts the Vulkan handles when `owner` is an ash device.
    pub fn from_rhi(owner: Arc<dyn RhiDevice>) -> Option<Self> {
        let native = owner.as_any().downcast_ref::<VulkanDevice>()?;
        let device_owner = &native.owner;
        let instance = device_owner.instance();
        let interop = Self {
            entry: instance.entry().clone(),
            instance: instance.raw().clone(),
            device: device_owner.raw().clone(),
            physical_device: device_owner.physical_device(),
            api_version: device_owner.api_version(),
            render_queue: (device_owner.queue_family_index(), device_owner.queue()),
            video_decode: device_owner.video_decode_queue(),
            enabled_extensions: Arc::clone(device_owner.enabled_extensions()),
            owner: Arc::clone(&owner),
        };
        Some(interop)
    }

    /// Vulkan loader entry of the device's instance.
    pub fn entry(&self) -> &ash::Entry {
        &self.entry
    }

    /// Vulkan instance owned by the device.
    pub fn instance(&self) -> &ash::Instance {
        &self.instance
    }

    /// Vulkan logical device owned by the RHI device.
    pub fn device(&self) -> &ash::Device {
        &self.device
    }

    /// Physical device the logical device was created from.
    pub fn physical_device(&self) -> vk::PhysicalDevice {
        self.physical_device
    }

    /// API version the instance and logical device were created for; core
    /// commands above it are unavailable even when the physical device reports them.
    pub fn api_version(&self) -> u32 {
        self.api_version
    }

    /// Queue family of the queue the device renders on. It supports graphics
    /// and compute, so it also accepts transfer commands.
    pub fn render_queue_family_index(&self) -> u32 {
        self.render_queue.0
    }

    /// Queue family requested for video decode during logical-device creation.
    pub fn queue_family_index(&self) -> Option<u32> {
        self.video_decode.map(|(queue, _)| queue.family_index)
    }

    /// Queue index requested for video decode within its family.
    pub fn queue_index(&self) -> Option<u32> {
        self.video_decode.map(|(queue, _)| queue.queue_index)
    }

    /// Whether the logical device enabled `extension`.
    pub fn has_device_extension(&self, extension: &CStr) -> bool {
        self.enabled_extensions.contains(&extension)
    }

    /// What the physical device reports for AV1 Main 8-bit 4:2:0 decode.
    ///
    /// A physical device without the AV1 video decode extensions answers
    /// `VK_ERROR_EXTENSION_NOT_PRESENT`; otherwise any result of
    /// `vkGetPhysicalDeviceVideoCapabilitiesKHR` other than `VK_SUCCESS` is
    /// returned as is.
    pub fn av1_decode_capabilities(&self) -> Result<Av1DecodeCapabilities, vk::Result> {
        // SAFETY: the retained RHI owner keeps this entry, instance and its
        // physical device alive for the call.
        unsafe { query_av1_video_capabilities(&self.entry, &self.instance, self.physical_device) }
    }

    /// Runs one externally synchronized operation against the video decode queue.
    ///
    /// Vulkan requires host access to a queue to be externally synchronized.
    /// The same gate protects the device's own submissions and presents, so
    /// this remains sound when the decode queue is also the rendering queue.
    pub fn with_video_queue<T>(&self, operation: impl FnOnce(vk::Queue) -> T) -> Option<T> {
        let native = self.owner.as_any().downcast_ref::<VulkanDevice>()?;
        let (_, queue) = self.video_decode?;
        Some(native.serialized(|| operation(queue)))
    }

    /// Runs one externally synchronized operation against the rendering queue,
    /// under the gate that protects the device's own submissions and presents.
    pub fn with_render_queue<T>(&self, operation: impl FnOnce(vk::Queue) -> T) -> Option<T> {
        let native = self.owner.as_any().downcast_ref::<VulkanDevice>()?;
        let (_, queue) = self.render_queue;
        Some(native.serialized(|| operation(queue)))
    }

    /// Returns the Vulkan image backing `texture`, when owned by this device.
    pub fn texture_image(&self, texture: TextureHandle) -> Option<vk::Image> {
        let native = self.owner.as_any().downcast_ref::<VulkanDevice>()?;
        native.serialized(|| lock(&native.textures).get(texture).ok().map(|image| image.value))
    }

    /// Queues external video-decode synchronization for the next RHI submission
    /// that reads `texture`, returning any unconsumed binary semaphore that was
    /// still pending for the same texture.
    pub fn queue_video_frame_sync(
        &self,
        texture: TextureHandle,
        wait_semaphore: Option<vk::Semaphore>,
        src_queue_family: Option<u32>,
        semaphore_owner: Option<Arc<dyn Any + Send + Sync>>,
    ) -> Option<vk::Semaphore> {
        let native = self.owner.as_any().downcast_ref::<VulkanDevice>()?;
        native.pending_video_syncs.queue(VideoFrameSync {
            texture,
            wait_semaphore,
            src_queue_family,
            semaphore_owner,
        })
    }
}

#[cfg(test)]
#[path = "../tests/vulkan/interop/mod.rs"]
mod tests;
