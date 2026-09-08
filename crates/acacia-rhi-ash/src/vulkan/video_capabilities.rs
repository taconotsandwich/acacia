use acacia_rhi::{Fact, RhiResult, VideoDecodeProfile};
use ash::vk;

use super::{device::VulkanDevice, features::has_extension, instance::VulkanError};

impl VulkanDevice {
    pub(super) fn video_decode_profile_support_impl(
        &self,
        profile: VideoDecodeProfile,
    ) -> RhiResult<Fact<bool>> {
        // SAFETY: the physical device and effective API version belong to the
        // live instance owned by this device.
        unsafe {
            video_decode_profile_support(
                self.owner.instance().entry(),
                self.owner.instance().raw(),
                self.owner.physical_device(),
                self.owner.api_version(),
                profile,
            )
        }
    }
}

/// Query a video decode profile on an existing Vulkan physical device.
///
/// # Safety
///
/// `physical_device` must belong to `instance`, both handles must remain live
/// for the call, and `api_version` must not exceed the API version available
/// from their loader and physical device.
pub unsafe fn video_decode_profile_support(
    entry: &ash::Entry,
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    api_version: u32,
    profile: VideoDecodeProfile,
) -> RhiResult<Fact<bool>> {
    let api_version = api_version.min(vk::API_VERSION_1_3);
    match profile {
        VideoDecodeProfile::Av1Main8Bit420 => {
            av1_video_decode_support(entry, instance, physical_device, api_version)
        }
    }
}

fn av1_video_decode_support(
    entry: &ash::Entry,
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    api_version: u32,
) -> RhiResult<Fact<bool>> {
    // SAFETY: the physical device belongs to this live instance and ash owns
    // the temporary extension-property storage.
    let extensions = unsafe { instance.enumerate_device_extension_properties(physical_device) }
        .map_err(|error| {
            VulkanError::from_vk("enumerate Vulkan video decode extensions", error).to_rhi_error()
        })?;
    let synchronization2 = has_extension(&extensions, ash::khr::synchronization2::NAME);
    if !video_queue_dependencies_available(api_version, synchronization2)
        || !has_extension(&extensions, ash::khr::video_queue::NAME)
        || !has_extension(&extensions, ash::khr::video_decode_queue::NAME)
        || !has_extension(&extensions, ash::khr::video_decode_av1::NAME)
        || !has_av1_video_decode_queue(instance, physical_device)
    {
        return Ok(Fact::exact(false));
    }

    let result = query_av1_video_capabilities(entry, instance, physical_device);
    if result == vk::Result::SUCCESS {
        Ok(Fact::exact(true))
    } else if is_unsupported_video_profile_result(result) {
        Ok(Fact::exact(false))
    } else {
        Err(
            VulkanError::from_vk("query Vulkan AV1 video decode capabilities", result)
                .to_rhi_error(),
        )
    }
}

fn video_queue_dependencies_available(api_version: u32, synchronization2: bool) -> bool {
    api_version >= vk::API_VERSION_1_3 || (api_version >= vk::API_VERSION_1_1 && synchronization2)
}

fn has_av1_video_decode_queue(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
) -> bool {
    // SAFETY: the physical device belongs to this live Vulkan 1.1 instance.
    let queue_count =
        unsafe { instance.get_physical_device_queue_family_properties2_len(physical_device) };
    let mut video_properties = vec![vk::QueueFamilyVideoPropertiesKHR::default(); queue_count];
    let queue_properties = {
        let mut roots = video_properties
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
    has_av1_video_decode_queue_properties(&queue_properties, &video_properties)
}

fn has_av1_video_decode_queue_properties(
    queue_properties: &[vk::QueueFamilyProperties],
    video_properties: &[vk::QueueFamilyVideoPropertiesKHR<'_>],
) -> bool {
    queue_properties
        .iter()
        .zip(video_properties)
        .any(|(queue, video)| {
            queue.queue_count > 0
                && queue.queue_flags.contains(vk::QueueFlags::VIDEO_DECODE_KHR)
                && video
                    .video_codec_operations
                    .contains(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
        })
}

fn query_av1_video_capabilities(
    entry: &ash::Entry,
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
) -> vk::Result {
    let mut av1_profile = vk::VideoDecodeAV1ProfileInfoKHR::default()
        .std_profile(vk::native::StdVideoAV1Profile_STD_VIDEO_AV1_PROFILE_MAIN)
        .film_grain_support(false);
    let profile = vk::VideoProfileInfoKHR::default()
        .video_codec_operation(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
        .chroma_subsampling(vk::VideoChromaSubsamplingFlagsKHR::TYPE_420)
        .luma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .chroma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .push_next(&mut av1_profile);
    let mut decode_capabilities = vk::VideoDecodeCapabilitiesKHR::default();
    let mut av1_capabilities = vk::VideoDecodeAV1CapabilitiesKHR::default();
    let mut capabilities = vk::VideoCapabilitiesKHR::default()
        .push_next(&mut decode_capabilities)
        .push_next(&mut av1_capabilities);
    let video_queue = ash::khr::video_queue::Instance::new(entry, instance);
    // SAFETY: the selected physical device and every initialized input/output
    // chain node remain alive for this synchronous query.
    unsafe {
        (video_queue.fp().get_physical_device_video_capabilities_khr)(
            physical_device,
            &profile,
            &mut capabilities,
        )
    }
}

fn is_unsupported_video_profile_result(result: vk::Result) -> bool {
    matches!(
        result,
        vk::Result::ERROR_VIDEO_PICTURE_LAYOUT_NOT_SUPPORTED_KHR
            | vk::Result::ERROR_VIDEO_PROFILE_OPERATION_NOT_SUPPORTED_KHR
            | vk::Result::ERROR_VIDEO_PROFILE_FORMAT_NOT_SUPPORTED_KHR
            | vk::Result::ERROR_VIDEO_PROFILE_CODEC_NOT_SUPPORTED_KHR
            | vk::Result::ERROR_VIDEO_STD_VERSION_NOT_SUPPORTED_KHR
    )
}

#[cfg(test)]
#[path = "../tests/vulkan/video_capabilities/mod.rs"]
mod tests;
