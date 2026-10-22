//! The `vkCmdPipelineBarrier2` entry point of the renderer's logical device.

use std::ffi::CStr;

use acacia_gpu::VulkanInterop;
use ash::vk;

/// Records synchronization2 pipeline barriers through whichever entry point
/// the logical device provides.
///
/// A device created for Vulkan 1.2 has the command only as the
/// `VK_KHR_synchronization2` alias; the core command is unavailable there even
/// when the physical device reports Vulkan 1.3.
#[derive(Clone, Copy)]
pub(crate) struct PipelineBarrier2(vk::PFN_vkCmdPipelineBarrier2);

impl PipelineBarrier2 {
    /// The command the logical device provides, or `None` when it has neither
    /// Vulkan 1.3 nor `VK_KHR_synchronization2`.
    pub(crate) fn command_name(interop: &VulkanInterop) -> Option<&'static CStr> {
        if interop.has_device_extension(ash::khr::synchronization2::NAME) {
            Some(c"vkCmdPipelineBarrier2KHR")
        } else if interop.api_version() >= vk::API_VERSION_1_3 {
            Some(c"vkCmdPipelineBarrier2")
        } else {
            None
        }
    }

    /// Loads the command [`Self::command_name`] names; the probe checked it.
    pub(crate) fn load(interop: &VulkanInterop) -> Self {
        if interop.has_device_extension(ash::khr::synchronization2::NAME) {
            let loader =
                ash::khr::synchronization2::Device::new(interop.instance(), interop.device());
            Self(loader.fp().cmd_pipeline_barrier2_khr)
        } else {
            Self(interop.device().fp_v1_3().cmd_pipeline_barrier2)
        }
    }

    /// Records one `vkCmdPipelineBarrier2`.
    ///
    /// # Safety
    ///
    /// `command_buffer` must be in the recording state on the device this was
    /// loaded from, and `dependency` must be valid for it.
    pub(crate) unsafe fn record(
        self,
        command_buffer: vk::CommandBuffer,
        dependency: &vk::DependencyInfo<'_>,
    ) {
        // SAFETY: the caller upholds the command's validity requirements.
        unsafe { (self.0)(command_buffer, dependency) }
    }
}
