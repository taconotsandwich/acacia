//! The queue and extensions a logical device opens for Vulkan Video decode.

use std::ffi::CStr;

use ash::vk;

use super::{features::has_extension, video_capabilities::video_queue_dependencies_available};

/// Device extensions every AV1 decode device enables.
pub(super) const AV1_DECODE_EXTENSIONS: [&CStr; 3] = [
    ash::khr::video_queue::NAME,
    ash::khr::video_decode_queue::NAME,
    ash::khr::video_decode_av1::NAME,
];

/// One queue family's flags, count, and video codec operations.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct VideoQueueFamily {
    pub queue_flags: vk::QueueFlags,
    pub queue_count: u32,
    pub codec_operations: vk::VideoCodecOperationFlagsKHR,
}

impl VideoQueueFamily {
    pub(super) fn decodes_av1(self) -> bool {
        self.queue_count > 0
            && self.queue_flags.contains(vk::QueueFlags::VIDEO_DECODE_KHR)
            && self
                .codec_operations
                .contains(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
    }
}

/// The video decode queue a logical device requested at creation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct VideoDecodeQueue {
    pub family_index: u32,
    pub queue_index: u32,
}

/// What a logical device adds to its creation to decode AV1.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct VideoDecodeSetup {
    pub queue: VideoDecodeQueue,
    pub extensions: Vec<&'static CStr>,
}

/// The AV1 decode queue and extensions for `physical_device`, or `None` when it
/// cannot decode AV1.
///
/// Below Vulkan 1.3 the video queue depends on `VK_KHR_synchronization2`, so the
/// setup enables that extension as well; the caller always enables its feature.
pub(super) fn video_decode_setup(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    api_version: u32,
    available: &[vk::ExtensionProperties],
) -> Option<VideoDecodeSetup> {
    let synchronization2 = has_extension(available, ash::khr::synchronization2::NAME);
    if !video_queue_dependencies_available(api_version, synchronization2)
        || AV1_DECODE_EXTENSIONS
            .iter()
            .any(|extension| !has_extension(available, extension))
        || !synchronization2_supported(instance, physical_device)
    {
        return None;
    }
    let family_index =
        select_video_decode_family(&video_queue_families(instance, physical_device))?;
    let mut extensions = AV1_DECODE_EXTENSIONS.to_vec();
    if api_version < vk::API_VERSION_1_3 {
        extensions.push(ash::khr::synchronization2::NAME);
    }
    Some(VideoDecodeSetup {
        queue: VideoDecodeQueue {
            family_index,
            queue_index: 0,
        },
        extensions,
    })
}

/// The family that decodes AV1 on this device.
///
/// A family that also transfers comes first, so a decoder can read its pictures
/// back on the queue that decoded them; among those, one without graphics comes
/// first, so decoding does not queue behind rendering.
pub(super) fn select_video_decode_family(families: &[VideoQueueFamily]) -> Option<u32> {
    families
        .iter()
        .enumerate()
        .filter(|(_, family)| family.decodes_av1())
        .min_by_key(|(_, family)| {
            (
                !family.queue_flags.contains(vk::QueueFlags::TRANSFER),
                family.queue_flags.contains(vk::QueueFlags::GRAPHICS),
            )
        })
        .and_then(|(index, _)| u32::try_from(index).ok())
}

pub(super) fn video_queue_families(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
) -> Vec<VideoQueueFamily> {
    // SAFETY: the physical device belongs to this live Vulkan 1.1 instance.
    let count =
        unsafe { instance.get_physical_device_queue_family_properties2_len(physical_device) };
    let mut video = vec![vk::QueueFamilyVideoPropertiesKHR::default(); count];
    let queue_properties = {
        let mut roots = video
            .iter_mut()
            .map(|video| vk::QueueFamilyProperties2::default().push_next(video))
            .collect::<Vec<_>>();
        // SAFETY: every output root and video pNext node is initialized and
        // lives until this synchronous query returns.
        unsafe {
            instance.get_physical_device_queue_family_properties2(physical_device, &mut roots)
        };
        roots
            .iter()
            .map(|root| root.queue_family_properties)
            .collect::<Vec<_>>()
    };
    queue_properties
        .into_iter()
        .zip(video)
        .map(|(queue, video)| VideoQueueFamily {
            queue_flags: queue.queue_flags,
            queue_count: queue.queue_count,
            codec_operations: video.video_codec_operations,
        })
        .collect()
}

/// Whether the device supports the synchronization2 feature.
///
/// The caller must have checked that Vulkan 1.3 or `VK_KHR_synchronization2`
/// makes the feature structure valid for this physical device.
fn synchronization2_supported(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
) -> bool {
    let mut synchronization2 = vk::PhysicalDeviceSynchronization2Features::default();
    let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut synchronization2);
    // SAFETY: the feature structure is valid for this device per the caller's
    // check and remains borrowed for this synchronous query.
    unsafe { instance.get_physical_device_features2(physical_device, &mut features) };
    synchronization2.synchronization2 != vk::FALSE
}

#[cfg(test)]
#[path = "../tests/vulkan/video_decode_queue/mod.rs"]
mod tests;
