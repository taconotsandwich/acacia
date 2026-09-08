//! Narrow access to the Vulkan device wgpu already owns.

use std::ffi::CStr;
use std::sync::Arc;

use acacia_rhi::RhiDevice;
use ash::vk;

use crate::device::{VideoQueueSelection, WgpuDevice};

/// Borrowed Vulkan handles backed by an owned reference to the active RHI device.
///
/// The ash wrappers in this value do not own their Vulkan handles. The private
/// RHI owner keeps wgpu's instance and device alive, and callers must never
/// destroy the instance, logical device, physical device, or queue returned by
/// this type. Resources a caller creates itself remain that caller's ownership.
#[derive(Clone)]
pub struct VulkanInterop {
    owner: Arc<dyn RhiDevice>,
    entry: ash::Entry,
    instance: ash::Instance,
    device: ash::Device,
    physical_device: vk::PhysicalDevice,
    queue: Option<vk::Queue>,
    queue_selection: Option<VideoQueueSelection>,
    enabled_extensions: Arc<[&'static CStr]>,
}

impl VulkanInterop {
    /// Extracts Vulkan handles when `owner` is wgpu's Vulkan backend.
    pub fn from_rhi(owner: Arc<dyn RhiDevice>) -> Option<Self> {
        #[cfg(any(target_os = "windows", target_os = "linux", target_os = "android"))]
        {
            let native = owner.as_any().downcast_ref::<WgpuDevice>()?;
            let selection = native.video_queue;

            // SAFETY: the returned HAL guards are inspected only long enough
            // to clone ash dispatch wrappers and copy non-owning handles. The
            // `owner` Arc retained below keeps every wgpu object alive, and
            // this module never destroys a wgpu-owned Vulkan object.
            let (entry, instance, device, physical_device, enabled_extensions) = unsafe {
                let hal_device = native.device.as_hal::<wgpu::hal::vulkan::Api>()?;
                let shared_instance = hal_device.shared_instance();
                (
                    shared_instance.entry().clone(),
                    shared_instance.raw_instance().clone(),
                    hal_device.raw_device().clone(),
                    hal_device.raw_physical_device(),
                    Arc::from(hal_device.enabled_device_extensions()),
                )
            };
            let queue = selection.map(|selection| {
                // SAFETY: `selection` is recorded from the exact queue create
                // info passed to vkCreateDevice. The owner keeps the logical
                // device alive for at least as long as this copied handle.
                unsafe { device.get_device_queue(selection.family_index, selection.queue_index) }
            });
            Some(Self {
                owner,
                entry,
                instance,
                device,
                physical_device,
                queue,
                queue_selection: selection,
                enabled_extensions,
            })
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "android")))]
        {
            let _ = owner
                .as_any()
                .downcast_ref::<WgpuDevice>()
                .and_then(|native| native.video_queue);
            let _ = owner;
            None
        }
    }

    /// Vulkan loader entry used by wgpu's instance.
    pub fn entry(&self) -> &ash::Entry {
        &self.entry
    }

    /// Vulkan instance owned by wgpu.
    pub fn instance(&self) -> &ash::Instance {
        &self.instance
    }

    /// Vulkan logical device owned by wgpu.
    pub fn device(&self) -> &ash::Device {
        &self.device
    }

    /// Physical device selected by the renderer.
    pub fn physical_device(&self) -> vk::PhysicalDevice {
        self.physical_device
    }

    /// Queue family requested for video decode during logical-device creation.
    pub fn queue_family_index(&self) -> Option<u32> {
        self.queue_selection.map(|selection| selection.family_index)
    }

    /// Queue index requested for video decode within its family.
    pub fn queue_index(&self) -> Option<u32> {
        self.queue_selection.map(|selection| selection.queue_index)
    }

    /// Whether the renderer's logical device enabled `extension`.
    pub fn has_device_extension(&self, extension: &CStr) -> bool {
        self.enabled_extensions.contains(&extension)
    }

    /// Runs one externally synchronized operation against the video queue.
    ///
    /// Vulkan requires host access to a queue to be externally synchronized.
    /// The same gate protects wgpu's own submissions, so this remains sound
    /// even when a device exposes only one queue shared by rendering and video.
    pub fn with_video_queue<T>(&self, operation: impl FnOnce(vk::Queue) -> T) -> Option<T> {
        let native = self.owner.as_any().downcast_ref::<WgpuDevice>()?;
        let queue = self.queue?;
        Some(native.serialized(|| operation(queue)))
    }
}
