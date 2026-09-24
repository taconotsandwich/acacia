//! Vulkan Video capability queries shared by the Vulkan-capable RHI backends.
//!
//! `acacia-rhi-ash` drives Vulkan directly and `acacia-rhi-wgpu` borrows the
//! Vulkan device wgpu owns; both answer `RhiDevice::video_decode_profile_support`
//! with the probe here. It sits below the backends so that neither links the
//! other: a release player links exactly one backend crate, and the build's
//! release-graph guard rejects a second one.

use std::ffi::CStr;

use acacia_rhi::{BackendId, Fact, RhiError, RhiResult, VideoDecodeProfile};
use ash::vk;

/// Device extensions every AV1 decode device enables.
pub const AV1_DECODE_EXTENSIONS: [&CStr; 3] = [
    ash::khr::video_queue::NAME,
    ash::khr::video_decode_queue::NAME,
    ash::khr::video_decode_av1::NAME,
];

/// One queue family's flags, count, and video codec operations.
#[derive(Debug, Clone, Copy, Default)]
pub struct VideoQueueFamily {
    pub queue_flags: vk::QueueFlags,
    pub queue_count: u32,
    pub codec_operations: vk::VideoCodecOperationFlagsKHR,
}

impl VideoQueueFamily {
    pub fn decodes_av1(self) -> bool {
        self.queue_count > 0
            && self.queue_flags.contains(vk::QueueFlags::VIDEO_DECODE_KHR)
            && self
                .codec_operations
                .contains(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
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

/// The caller upholds `video_decode_profile_support`'s safety contract.
fn av1_video_decode_support(
    entry: &ash::Entry,
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    api_version: u32,
) -> RhiResult<Fact<bool>> {
    // SAFETY: the physical device belongs to this live instance and ash owns
    // the temporary extension-property storage.
    let extensions = unsafe { instance.enumerate_device_extension_properties(physical_device) }
        .map_err(|error| backend_error("enumerate Vulkan video decode extensions", error))?;
    let synchronization2 = has_extension(&extensions, ash::khr::synchronization2::NAME);
    if !video_queue_dependencies_available(api_version, synchronization2)
        || !has_extension(&extensions, ash::khr::video_queue::NAME)
        || !has_extension(&extensions, ash::khr::video_decode_queue::NAME)
        || !has_extension(&extensions, ash::khr::video_decode_av1::NAME)
        || !has_av1_video_decode_queue(instance, physical_device)
    {
        return Ok(Fact::exact(false));
    }

    // SAFETY: the physical device belongs to this live instance, per the
    // caller's contract.
    match unsafe { query_av1_video_capabilities(entry, instance, physical_device) } {
        Ok(_) => Ok(Fact::exact(true)),
        Err(result) if is_unsupported_video_profile_result(result) => Ok(Fact::exact(false)),
        Err(result) => Err(backend_error(
            "query Vulkan AV1 video decode capabilities",
            result,
        )),
    }
}

/// The backend error the RHI reports for a failed Vulkan call, in the shape
/// the ash backend gives its own Vulkan errors.
fn backend_error(operation: &'static str, error: vk::Result) -> RhiError {
    RhiError::Backend {
        backend: BackendId::VULKAN,
        code: format!("{error:?}"),
        message: format!("{operation}: {error}"),
    }
}

fn has_extension(properties: &[vk::ExtensionProperties], name: &CStr) -> bool {
    properties.iter().any(
        |property| matches!(property.extension_name_as_c_str(), Ok(candidate) if candidate == name),
    )
}

/// Whether the video queue's dependencies are available: Vulkan 1.3, or
/// Vulkan 1.1 with `VK_KHR_synchronization2`.
pub fn video_queue_dependencies_available(api_version: u32, synchronization2: bool) -> bool {
    api_version >= vk::API_VERSION_1_3 || (api_version >= vk::API_VERSION_1_1 && synchronization2)
}

/// The caller upholds `video_decode_profile_support`'s safety contract.
fn has_av1_video_decode_queue(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
) -> bool {
    // SAFETY: the physical device belongs to this live Vulkan 1.1 instance,
    // per the caller's contract.
    unsafe { video_queue_families(instance, physical_device) }
        .into_iter()
        .any(VideoQueueFamily::decodes_av1)
}

/// The flags, queue counts and video codec operations of every queue family
/// of `physical_device`.
///
/// # Safety
///
/// `physical_device` must belong to `instance`, a live Vulkan 1.1 instance.
pub unsafe fn video_queue_families(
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

/// What a physical device reports for AV1 Main 8-bit 4:2:0 decode, copied out
/// of the capability query's output chain.
#[derive(Clone, Copy)]
pub struct Av1DecodeCapabilities {
    /// `VkVideoCapabilitiesKHR::flags`.
    pub flags: vk::VideoCapabilityFlagsKHR,
    /// `VkVideoCapabilitiesKHR::minBitstreamBufferSizeAlignment`.
    pub min_bitstream_buffer_size_alignment: vk::DeviceSize,
    /// `VkVideoCapabilitiesKHR::minCodedExtent`.
    pub min_coded_extent: vk::Extent2D,
    /// `VkVideoCapabilitiesKHR::maxCodedExtent`.
    pub max_coded_extent: vk::Extent2D,
    /// `VkVideoCapabilitiesKHR::maxDpbSlots`.
    pub max_dpb_slots: u32,
    /// `VkVideoCapabilitiesKHR::maxActiveReferencePictures`.
    pub max_active_reference_pictures: u32,
    /// `VkVideoCapabilitiesKHR::stdHeaderVersion`.
    pub std_header_version: vk::ExtensionProperties,
    /// `VkVideoDecodeCapabilitiesKHR::flags`.
    pub decode_flags: vk::VideoDecodeCapabilityFlagsKHR,
    /// `VkVideoDecodeAV1CapabilitiesKHR::maxLevel`.
    pub max_level: vk::native::StdVideoAV1Level,
}

/// Runs `vkGetPhysicalDeviceVideoCapabilitiesKHR` for AV1 Main 8-bit 4:2:0
/// on a physical device of the live `instance`.
///
/// A device that lacks one of the AV1 video decode extensions is answered
/// with `VK_ERROR_EXTENSION_NOT_PRESENT` before the query runs; any other
/// result that is not `VK_SUCCESS` is returned unchanged.
///
/// # Safety
///
/// `physical_device` must belong to `instance`, and both handles and `entry`,
/// the loader `instance` came from, must remain live for the call.
pub unsafe fn query_av1_video_capabilities(
    entry: &ash::Entry,
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
) -> Result<Av1DecodeCapabilities, vk::Result> {
    // SAFETY: the physical device belongs to this live instance and ash owns
    // the temporary extension-property storage.
    let extensions = unsafe { instance.enumerate_device_extension_properties(physical_device) }?;
    if AV1_DECODE_EXTENSIONS
        .iter()
        .any(|extension| !has_extension(&extensions, extension))
    {
        return Err(vk::Result::ERROR_EXTENSION_NOT_PRESENT);
    }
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
    // SAFETY: the physical device of this live instance reports every AV1
    // video decode extension, so each node of both chains is a valid structure
    // for the query, and the nodes stay alive until it returns.
    let result = unsafe {
        (video_queue.fp().get_physical_device_video_capabilities_khr)(
            physical_device,
            &profile,
            &mut capabilities,
        )
    };
    if result != vk::Result::SUCCESS {
        return Err(result);
    }
    // The chain nodes are read after the root's last field, once its borrows end.
    Ok(Av1DecodeCapabilities {
        flags: capabilities.flags,
        min_bitstream_buffer_size_alignment: capabilities.min_bitstream_buffer_size_alignment,
        min_coded_extent: capabilities.min_coded_extent,
        max_coded_extent: capabilities.max_coded_extent,
        max_dpb_slots: capabilities.max_dpb_slots,
        max_active_reference_pictures: capabilities.max_active_reference_pictures,
        std_header_version: capabilities.std_header_version,
        decode_flags: decode_capabilities.flags,
        max_level: av1_capabilities.max_level,
    })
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
#[path = "tests/mod.rs"]
mod tests;
