use std::ffi::CStr;

use acacia_gpu::{GpuDevice, VideoDecodeProfile, VulkanInterop};
use ash::vk;
use ash::vk::native::StdVideoAV1Profile_STD_VIDEO_AV1_PROFILE_MAIN;

use crate::probe::DpbLayout;
use crate::session::{ACTIVE_REFERENCE_PICTURE_COUNT, DPB_SLOT_COUNT};

#[derive(Clone, Copy)]
pub(super) struct PhysicalDeviceSupport {
    pub(super) dpb_layout: DpbLayout,
    pub(super) minimum_width: u32,
    pub(super) minimum_height: u32,
}

/// What the physical device behind `device` reports for AV1 Main 8-bit 4:2:0
/// decode, read without the backend under test.
///
/// A device whose own profile fact says it decodes AV1 must lend its Vulkan
/// device to the decoder, so that fact is checked before anything else.
pub(super) fn physical_device_support(device: &GpuDevice) -> Option<PhysicalDeviceSupport> {
    let decodes = device
        .video_decode_profile_support(VideoDecodeProfile::Av1Main8Bit420)
        .expect("the renderer device answers the AV1 profile query")
        == Some(true);
    let Some(interop) = device.vulkan_interop() else {
        assert!(
            !decodes,
            "the renderer device decodes AV1 Main 8-bit 4:2:0 but lends no Vulkan device to decode it on"
        );
        return None;
    };
    let instance = interop.instance();
    let physical_device = interop.physical_device();
    // SAFETY: the physical-device handle belongs to the renderer's live instance.
    let properties = unsafe { instance.get_physical_device_properties(physical_device) };
    // SAFETY: the physical-device handle belongs to the renderer's live
    // instance, and ash owns the temporary result allocation.
    let Ok(extensions) =
        (unsafe { instance.enumerate_device_extension_properties(physical_device) })
    else {
        return None;
    };
    let required = [
        ash::khr::video_queue::NAME,
        ash::khr::video_decode_queue::NAME,
        ash::khr::video_decode_av1::NAME,
    ];
    if required.iter().any(|required| {
        !extensions.iter().any(|extension| {
            extension
                .extension_name_as_c_str()
                .is_ok_and(|name| name == *required)
        })
    }) {
        return None;
    }
    // Vulkan Video depends on synchronization2: core from Vulkan 1.3, an
    // extension before it.
    let synchronization2_extension = extensions.iter().any(|extension| {
        extension
            .extension_name_as_c_str()
            .is_ok_and(|name| name == ash::khr::synchronization2::NAME)
    });
    if properties.api_version < vk::API_VERSION_1_3 && !synchronization2_extension {
        return None;
    }
    let required_instance_procedures = [
        c"vkGetPhysicalDeviceQueueFamilyProperties2",
        c"vkGetPhysicalDeviceFeatures2",
        c"vkGetPhysicalDeviceVideoCapabilitiesKHR",
        c"vkGetPhysicalDeviceVideoFormatPropertiesKHR",
    ];
    if required_instance_procedures
        .iter()
        .any(|name| !instance_proc_is_present(&interop, name))
    {
        return None;
    }

    let mut synchronization2 = vk::PhysicalDeviceSynchronization2Features::default();
    let mut features = vk::PhysicalDeviceFeatures2 {
        p_next: std::ptr::from_mut(&mut synchronization2).cast(),
        ..Default::default()
    };
    // SAFETY: the feature-query procedure was checked above, the physical
    // device belongs to this instance, and the writable pNext chain is stable.
    unsafe { instance.get_physical_device_features2(physical_device, &mut features) };
    if synchronization2.synchronization2 == 0 {
        return None;
    }

    let mut count = 0_u32;
    // SAFETY: this checked instance procedure receives a valid physical device;
    // a null output pointer requests only the queue-family count.
    unsafe {
        (instance
            .fp_v1_1()
            .get_physical_device_queue_family_properties2)(
            physical_device,
            &mut count,
            std::ptr::null_mut(),
        )
    };
    let mut video = vec![vk::QueueFamilyVideoPropertiesKHR::default(); count as usize];
    let mut queues = vec![vk::QueueFamilyProperties2::default(); count as usize];
    for (queue, video) in queues.iter_mut().zip(&mut video) {
        queue.p_next = std::ptr::from_mut(video).cast();
    }
    let capacity = count;
    // SAFETY: both output vectors contain `capacity` initialized writable
    // entries, and each pNext points to its matching stable video entry.
    unsafe {
        (instance
            .fp_v1_1()
            .get_physical_device_queue_family_properties2)(
            physical_device,
            &mut count,
            queues.as_mut_ptr(),
        )
    };
    let queue_support = queues
        .iter()
        .zip(&video)
        .take(count.min(capacity) as usize)
        .any(|(queue, video)| {
            queue.queue_family_properties.queue_count > 0
                && queue
                    .queue_family_properties
                    .queue_flags
                    .contains(vk::QueueFlags::VIDEO_DECODE_KHR | vk::QueueFlags::TRANSFER)
                && video
                    .video_codec_operations
                    .contains(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
        });
    if !queue_support {
        return None;
    }

    let mut av1_profile = vk::VideoDecodeAV1ProfileInfoKHR::default()
        .std_profile(StdVideoAV1Profile_STD_VIDEO_AV1_PROFILE_MAIN)
        .film_grain_support(false);
    let profile = vk::VideoProfileInfoKHR::default()
        .video_codec_operation(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
        .chroma_subsampling(vk::VideoChromaSubsamplingFlagsKHR::TYPE_420)
        .luma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .chroma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .push_next(&mut av1_profile);
    let mut decode = vk::VideoDecodeCapabilitiesKHR::default();
    let mut av1 = vk::VideoDecodeAV1CapabilitiesKHR {
        p_next: std::ptr::from_mut(&mut decode).cast(),
        ..Default::default()
    };
    let mut capabilities = vk::VideoCapabilitiesKHR {
        p_next: std::ptr::from_mut(&mut av1).cast(),
        ..Default::default()
    };
    let loader = ash::khr::video_queue::Instance::new(interop.entry(), instance);
    // SAFETY: the profile and writable capability chains remain alive for this
    // checked instance call and contain the required AV1/decode structures.
    let result = unsafe {
        (loader.fp().get_physical_device_video_capabilities_khr)(
            physical_device,
            &profile,
            &mut capabilities,
        )
    };
    if result != vk::Result::SUCCESS
        || capabilities.max_dpb_slots < DPB_SLOT_COUNT as u32
        || capabilities.max_active_reference_pictures < ACTIVE_REFERENCE_PICTURE_COUNT
    {
        return None;
    }
    let dpb_layout = DpbLayout::from_capabilities(capabilities.flags);

    let distinct = decode
        .flags
        .contains(vk::VideoDecodeCapabilityFlagsKHR::DPB_AND_OUTPUT_DISTINCT)
        && physical_profile_has_format(
            &interop,
            vk::ImageUsageFlags::VIDEO_DECODE_DST_KHR | vk::ImageUsageFlags::TRANSFER_SRC,
        )
        && physical_profile_has_format(
            &interop,
            vk::ImageUsageFlags::VIDEO_DECODE_DPB_KHR | vk::ImageUsageFlags::TRANSFER_SRC,
        );
    let coincide = decode
        .flags
        .contains(vk::VideoDecodeCapabilityFlagsKHR::DPB_AND_OUTPUT_COINCIDE)
        && physical_profile_has_format(
            &interop,
            vk::ImageUsageFlags::VIDEO_DECODE_DST_KHR
                | vk::ImageUsageFlags::VIDEO_DECODE_DPB_KHR
                | vk::ImageUsageFlags::TRANSFER_SRC,
        );
    (distinct || coincide).then_some(PhysicalDeviceSupport {
        dpb_layout,
        minimum_width: capabilities.min_coded_extent.width,
        minimum_height: capabilities.min_coded_extent.height,
    })
}

fn physical_profile_has_format(interop: &VulkanInterop, usage: vk::ImageUsageFlags) -> bool {
    let mut av1_profile = vk::VideoDecodeAV1ProfileInfoKHR::default()
        .std_profile(StdVideoAV1Profile_STD_VIDEO_AV1_PROFILE_MAIN)
        .film_grain_support(false);
    let profile = vk::VideoProfileInfoKHR::default()
        .video_codec_operation(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
        .chroma_subsampling(vk::VideoChromaSubsamplingFlagsKHR::TYPE_420)
        .luma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .chroma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .push_next(&mut av1_profile);
    let profiles = [profile];
    let mut profile_list = vk::VideoProfileListInfoKHR::default().profiles(&profiles);
    let format_info = vk::PhysicalDeviceVideoFormatInfoKHR::default()
        .image_usage(usage)
        .push_next(&mut profile_list);
    let loader = ash::khr::video_queue::Instance::new(interop.entry(), interop.instance());
    let physical_device = interop.physical_device();
    let mut count = 0_u32;
    // SAFETY: the checked procedure receives a live physical device and profile
    // chain; a null output pointer requests the format count only.
    let first = unsafe {
        (loader.fp().get_physical_device_video_format_properties_khr)(
            physical_device,
            &format_info,
            &mut count,
            std::ptr::null_mut(),
        )
    };
    if first != vk::Result::SUCCESS || count == 0 {
        return false;
    }

    for _ in 0..4 {
        let mut formats = vec![vk::VideoFormatPropertiesKHR::default(); count as usize];
        let capacity = count;
        // SAFETY: `formats` has `capacity` initialized writable entries and the
        // profile chain remains alive and stable for this checked procedure.
        let result = unsafe {
            (loader.fp().get_physical_device_video_format_properties_khr)(
                physical_device,
                &format_info,
                &mut count,
                formats.as_mut_ptr(),
            )
        };
        if result == vk::Result::SUCCESS {
            formats.truncate(count.min(capacity) as usize);
            return formats
                .iter()
                .any(|format| physical_format_is_usable(format, usage));
        }
        if result != vk::Result::INCOMPLETE {
            return false;
        }
        count = 0;
        // SAFETY: after an incomplete enumeration, the same live profile chain
        // is used with a null output pointer to obtain a fresh count.
        let recount = unsafe {
            (loader.fp().get_physical_device_video_format_properties_khr)(
                physical_device,
                &format_info,
                &mut count,
                std::ptr::null_mut(),
            )
        };
        if recount != vk::Result::SUCCESS || count == 0 {
            return false;
        }
    }
    false
}

fn physical_format_is_usable(
    format: &vk::VideoFormatPropertiesKHR<'_>,
    usage: vk::ImageUsageFlags,
) -> bool {
    let mapping = format.component_mapping;
    matches!(
        format.format,
        vk::Format::G8_B8_R8_3PLANE_420_UNORM | vk::Format::G8_B8R8_2PLANE_420_UNORM
    ) && format.image_type == vk::ImageType::TYPE_2D
        && matches!(
            format.image_tiling,
            vk::ImageTiling::OPTIMAL | vk::ImageTiling::LINEAR
        )
        && format.image_usage_flags.contains(usage)
        && mapping.r == vk::ComponentSwizzle::IDENTITY
        && mapping.g == vk::ComponentSwizzle::IDENTITY
        && mapping.b == vk::ComponentSwizzle::IDENTITY
        && mapping.a == vk::ComponentSwizzle::IDENTITY
}

fn instance_proc_is_present(interop: &VulkanInterop, name: &CStr) -> bool {
    // SAFETY: querying an address does not invoke it; the retained instance is
    // live and every caller supplies a NUL-terminated static name.
    unsafe {
        interop
            .entry()
            .get_instance_proc_addr(interop.instance().handle(), name.as_ptr())
            .is_some()
    }
}
