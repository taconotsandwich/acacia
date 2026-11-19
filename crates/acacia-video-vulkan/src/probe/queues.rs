//! The queue families AV1 decode and its readback run on.

use acacia_gpu::VulkanInterop;
use acacia_video::decode::registry::Unsupported;
use ash::vk;

use super::{Readback, unsupported};

#[derive(Clone, Copy)]
pub(super) struct QueueFamilyCapabilities {
    queue_flags: vk::QueueFlags,
    queue_count: u32,
    codec_operations: vk::VideoCodecOperationFlagsKHR,
}

impl QueueFamilyCapabilities {
    pub(super) fn supports_av1_decode(self) -> bool {
        self.queue_count > 0
            && self.queue_flags.contains(vk::QueueFlags::VIDEO_DECODE_KHR)
            && self
                .codec_operations
                .contains(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
    }

    /// Vulkan guarantees transfer support to graphics and compute families
    /// whether or not they also report TRANSFER.
    fn transfers(self) -> bool {
        self.queue_flags.intersects(
            vk::QueueFlags::TRANSFER | vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE,
        )
    }
}

pub(super) fn queue_family_properties(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
) -> Vec<QueueFamilyCapabilities> {
    let mut count = 0_u32;
    // SAFETY: the checked procedure belongs to this live instance and the
    // physical-device handle is valid; null output requests only the count.
    unsafe {
        (instance
            .fp_v1_1()
            .get_physical_device_queue_family_properties2)(
            physical_device,
            &mut count,
            std::ptr::null_mut(),
        )
    };
    let mut video_properties = vec![vk::QueueFamilyVideoPropertiesKHR::default(); count as usize];
    let families = {
        let mut properties = video_properties
            .iter_mut()
            .map(|video| vk::QueueFamilyProperties2::default().push_next(video))
            .collect::<Vec<_>>();
        let capacity = count;
        // SAFETY: the writable root array has `capacity` initialized elements,
        // and each root's pNext is its own initialized video-properties element,
        // which stays borrowed and alive until this synchronous query returns.
        unsafe {
            (instance
                .fp_v1_1()
                .get_physical_device_queue_family_properties2)(
                physical_device,
                &mut count,
                properties.as_mut_ptr(),
            )
        };
        let written = usize::try_from(count.min(capacity)).unwrap_or(properties.len());
        properties
            .iter()
            .take(written)
            .map(|properties| properties.queue_family_properties)
            .collect::<Vec<_>>()
    };
    families
        .into_iter()
        .zip(video_properties)
        .map(|(family, video)| QueueFamilyCapabilities {
            queue_flags: family.queue_flags,
            queue_count: family.queue_count,
            codec_operations: video.video_codec_operations,
        })
        .collect()
}

pub(super) fn queue_family_report(properties: &[QueueFamilyCapabilities]) -> String {
    properties
        .iter()
        .enumerate()
        .map(|(index, properties)| {
            format!(
                "{index}:flags={:?},count={},videoCodecOperations={:?}",
                properties.queue_flags, properties.queue_count, properties.codec_operations
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

pub(super) fn validate_recorded_queue(
    family: u32,
    queue: u32,
    properties: &[QueueFamilyCapabilities],
) -> Result<(), Unsupported> {
    let Some(properties) = properties.get(family as usize) else {
        return Err(unsupported(format!(
            "physical device recorded logical video queue family {family}, but only {} families were reported",
            properties.len()
        )));
    };
    if !properties.supports_av1_decode() || queue >= properties.queue_count {
        return Err(unsupported(format!(
            "physical device recorded logical video queue family {family} index {queue}, but that family reported flags {:?}, queue_count {}, and videoCodecOperations {:?}; the backend requires VIDEO_DECODE_KHR, a nonzero count containing index {queue}, and DECODE_AV1",
            properties.queue_flags, properties.queue_count, properties.codec_operations
        )));
    }
    Ok(())
}

/// Reads back on the decode queue when its family transfers, else on the
/// renderer's queue, whose family must then be another one that transfers.
pub(super) fn select_readback(
    interop: &VulkanInterop,
    decode_family: u32,
    properties: &[QueueFamilyCapabilities],
) -> Result<Readback, Unsupported> {
    if properties
        .get(decode_family as usize)
        .is_some_and(|family| family.queue_flags.contains(vk::QueueFlags::TRANSFER))
    {
        return Ok(Readback::DecodeQueue);
    }
    let family_index = interop.render_queue_family_index();
    if family_index == decode_family
        || !properties
            .get(family_index as usize)
            .is_some_and(|family| family.transfers())
    {
        return Err(unsupported(format!(
            "video decode family {decode_family} cannot transfer, and the renderer's queue family {family_index} cannot read its pictures back either; reported families: {}",
            queue_family_report(properties)
        )));
    }
    if interop.with_render_queue(|_| ()).is_none() {
        return Err(unsupported(format!(
            "video decode family {decode_family} cannot transfer, and the renderer's queue family {family_index} has no queue handle to read its pictures back on"
        )));
    }
    Ok(Readback::RenderQueue { family_index })
}
