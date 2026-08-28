mod formats;
mod layout;

use std::ffi::{CStr, CString};

use acacia_gpu::VulkanInterop;
use acacia_video::decode::registry::Unsupported;
use ash::vk;
use ash::vk::native::StdVideoAV1Level;
use ash::vk::native::StdVideoAV1Profile_STD_VIDEO_AV1_PROFILE_MAIN;

use crate::session::{ACTIVE_REFERENCE_PICTURE_COUNT, DPB_SLOT_COUNT};

pub(crate) use self::formats::{format_report, preferred_420_format};
pub(crate) use self::layout::DpbLayout;

const REQUIRED_DEVICE_EXTENSIONS: [&CStr; 3] = [
    ash::khr::video_queue::NAME,
    ash::khr::video_decode_queue::NAME,
    ash::khr::video_decode_av1::NAME,
];

/// Image format facts reported for the AV1 profile by the physical device.
#[derive(Clone, Copy)]
pub(crate) struct ImageFormat {
    pub(super) format: vk::Format,
    pub(super) component_mapping: vk::ComponentMapping,
    pub(super) supported_create_flags: vk::ImageCreateFlags,
    pub(super) image_type: vk::ImageType,
    pub(super) tiling: vk::ImageTiling,
    pub(super) usage: vk::ImageUsageFlags,
}

impl From<vk::VideoFormatPropertiesKHR<'_>> for ImageFormat {
    fn from(value: vk::VideoFormatPropertiesKHR<'_>) -> Self {
        Self {
            format: value.format,
            component_mapping: value.component_mapping,
            supported_create_flags: value.image_create_flags,
            image_type: value.image_type,
            tiling: value.image_tiling,
            usage: value.image_usage_flags,
        }
    }
}

impl ImageFormat {
    /// Chooses the ordinary directly bound image path used by this backend.
    ///
    /// `VkVideoFormatPropertiesKHR::imageCreateFlags` is a supported-bit mask,
    /// not a set of required flags. Requesting none avoids opting into sparse,
    /// protected, or disjoint behavior that needs different allocation and
    /// command submission machinery.
    pub(crate) fn direct_create_flags(self) -> vk::ImageCreateFlags {
        vk::ImageCreateFlags::empty()
    }
}

/// Whether decode output must be separate from the decoded-picture buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OutputMode {
    /// The driver writes the display image and DPB setup slot separately.
    Distinct,
    /// The decoded DPB setup slot is also the display image.
    Coincide,
}

/// Device facts proven by [`probe_vulkan`] and consumed by session creation.
#[derive(Clone)]
pub(crate) struct ProbeSupport {
    pub(super) queue_family_index: u32,
    pub(super) capabilities: VideoCapabilities,
    pub(super) output_mode: OutputMode,
    pub(super) dpb_layout: DpbLayout,
    pub(super) picture_format: ImageFormat,
    pub(super) reference_format: ImageFormat,
}

/// Scalar video capability values copied out of Vulkan's temporary pNext chain.
#[derive(Clone, Copy)]
pub(crate) struct VideoCapabilities {
    pub(super) min_bitstream_size_alignment: vk::DeviceSize,
    pub(super) min_coded_extent: vk::Extent2D,
    pub(super) max_coded_extent: vk::Extent2D,
    pub(super) max_dpb_slots: u32,
    pub(super) max_active_reference_pictures: u32,
    pub(super) max_level: StdVideoAV1Level,
    pub(super) std_header_version: vk::ExtensionProperties,
}

#[derive(Clone, Copy)]
struct QueueFamilyCapabilities {
    queue_flags: vk::QueueFlags,
    queue_count: u32,
    codec_operations: vk::VideoCodecOperationFlagsKHR,
}

impl QueueFamilyCapabilities {
    fn supports_av1_decode(self) -> bool {
        self.queue_count > 0
            && self
                .queue_flags
                .contains(vk::QueueFlags::VIDEO_DECODE_KHR | vk::QueueFlags::TRANSFER)
            && self
                .codec_operations
                .contains(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
    }
}

/// Probes the renderer-owned Vulkan device for AV1 Main, 8-bit, 4:2:0 decode.
///
/// Checks deliberately follow the dependency order of Vulkan Video: an
/// interop instance, physical extensions, a decode queue family, profile
/// capabilities, then logical-device enablement and the recorded queue.
pub(crate) fn probe_vulkan(interop: Option<&VulkanInterop>) -> Result<ProbeSupport, Unsupported> {
    let interop = interop.ok_or_else(|| {
        unsupported("the renderer does not own a Vulkan instance on this platform")
    })?;
    let instance = interop.instance();
    let physical_device = interop.physical_device();
    let device_name = physical_device_name(instance, physical_device);

    let extensions = physical_extensions(instance, physical_device, &device_name)?;
    let missing = REQUIRED_DEVICE_EXTENSIONS
        .iter()
        .filter(|required| {
            !extensions
                .iter()
                .any(|found| found.as_c_str() == **required)
        })
        .map(|name| name.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Err(unsupported(format!(
            "physical device {device_name:?} is missing extension(s) {}; reported required-extension state: {}",
            missing.join(", "),
            extension_state(&extensions)
        )));
    }

    require_instance_proc(interop, c"vkGetPhysicalDeviceQueueFamilyProperties2")?;
    let queue_properties = queue_family_properties(instance, physical_device);
    let advertised_queue_family = queue_properties
        .iter()
        .position(|properties| properties.supports_av1_decode())
        .map(|index| index as u32)
        .ok_or_else(|| {
            unsupported(format!(
                "physical device {device_name:?} has no queue family with VK_QUEUE_VIDEO_DECODE_BIT_KHR, VK_QUEUE_TRANSFER_BIT, a nonzero queue count, and VK_VIDEO_CODEC_OPERATION_DECODE_AV1_BIT_KHR; reported families: {}",
                queue_family_report(&queue_properties)
            ))
        })?;
    require_instance_proc(interop, c"vkGetPhysicalDeviceVideoCapabilitiesKHR")?;
    let (capabilities, decode_flags, dpb_layout) =
        query_capabilities(interop, physical_device, &device_name)?;
    require_synchronization2(interop, physical_device, &device_name)?;

    let logical_missing = REQUIRED_DEVICE_EXTENSIONS
        .iter()
        .filter(|extension| !interop.has_device_extension(extension))
        .map(|name| name.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    if !logical_missing.is_empty() {
        return Err(unsupported(format!(
            "physical device {device_name:?} accepts AV1 Main 8-bit 4:2:0, but the renderer's logical device did not enable {}; enabled-state: {}",
            logical_missing.join(", "),
            logical_extension_state(interop)
        )));
    }

    let recorded_family = interop.queue_family_index().ok_or_else(|| {
        unsupported(format!(
            "physical device {device_name:?} reports video decode family {advertised_queue_family}, but the logical device recorded no video queue"
        ))
    })?;
    let recorded_queue = interop.queue_index().ok_or_else(|| {
        unsupported(format!(
            "physical device {device_name:?} reports video decode family {advertised_queue_family}, but the logical device recorded no queue index"
        ))
    })?;
    validate_recorded_queue(
        &device_name,
        recorded_family,
        recorded_queue,
        &queue_properties,
    )?;
    if interop.with_video_queue(|_| ()).is_none() {
        return Err(unsupported(format!(
            "physical device {device_name:?} recorded video queue family {recorded_family} index {recorded_queue}, but no queue handle is available"
        )));
    }
    if capabilities.max_dpb_slots < DPB_SLOT_COUNT as u32
        || capabilities.max_active_reference_pictures < ACTIVE_REFERENCE_PICTURE_COUNT
    {
        return Err(unsupported(format!(
            "physical device {device_name:?} accepts AV1 Main 8-bit 4:2:0 but reported maxDpbSlots={} and maxActiveReferencePictures={}; AV1 decode requests {} slots and {} active references",
            capabilities.max_dpb_slots,
            capabilities.max_active_reference_pictures,
            DPB_SLOT_COUNT,
            ACTIVE_REFERENCE_PICTURE_COUNT
        )));
    }

    require_instance_proc(interop, c"vkGetPhysicalDeviceVideoFormatPropertiesKHR")?;
    require_device_procs(interop, &device_name)?;
    let (output_mode, picture_format, reference_format) =
        select_formats(interop, physical_device, &device_name, decode_flags)?;

    Ok(ProbeSupport {
        queue_family_index: recorded_family,
        capabilities,
        output_mode,
        dpb_layout,
        picture_format,
        reference_format,
    })
}

fn unsupported(detail: impl Into<String>) -> Unsupported {
    Unsupported::NoDeviceSupport(detail.into())
}

fn physical_device_name(instance: &ash::Instance, physical_device: vk::PhysicalDevice) -> String {
    // SAFETY: `physical_device` belongs to `instance`; Vulkan initializes the
    // fixed-size device-name array with a terminating NUL byte.
    unsafe {
        let properties = instance.get_physical_device_properties(physical_device);
        CStr::from_ptr(properties.device_name.as_ptr())
            .to_string_lossy()
            .into_owned()
    }
}

fn physical_extensions(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    device_name: &str,
) -> Result<Vec<CString>, Unsupported> {
    // SAFETY: the physical-device handle belongs to this live instance and the
    // ash method owns the output allocation for the duration of the call.
    let properties = unsafe { instance.enumerate_device_extension_properties(physical_device) }
        .map_err(|result| {
            unsupported(format!(
                "could not enumerate extensions for physical device {device_name:?}: {result:?}"
            ))
        })?;
    Ok(properties
        .iter()
        .map(|property| {
            // SAFETY: Vulkan extension names are fixed NUL-terminated arrays.
            unsafe { CStr::from_ptr(property.extension_name.as_ptr()) }.to_owned()
        })
        .collect())
}

fn extension_state(extensions: &[CString]) -> String {
    REQUIRED_DEVICE_EXTENSIONS
        .iter()
        .map(|required| {
            let present = extensions.iter().any(|found| found.as_c_str() == *required);
            format!("{}={present}", required.to_string_lossy())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn logical_extension_state(interop: &VulkanInterop) -> String {
    REQUIRED_DEVICE_EXTENSIONS
        .iter()
        .map(|extension| {
            format!(
                "{}={}",
                extension.to_string_lossy(),
                interop.has_device_extension(extension)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn queue_family_properties(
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
    let mut properties = vec![vk::QueueFamilyProperties2::default(); count as usize];
    for (properties, video) in properties.iter_mut().zip(&mut video_properties) {
        properties.p_next = std::ptr::from_mut(video).cast();
    }
    let capacity = count;
    // SAFETY: both writable arrays have `capacity` initialized elements and
    // every root points to its stable, initialized video-properties element.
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
        .into_iter()
        .zip(video_properties)
        .take(written)
        .map(|(properties, video)| QueueFamilyCapabilities {
            queue_flags: properties.queue_family_properties.queue_flags,
            queue_count: properties.queue_family_properties.queue_count,
            codec_operations: video.video_codec_operations,
        })
        .collect()
}

fn queue_family_report(properties: &[QueueFamilyCapabilities]) -> String {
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

fn validate_recorded_queue(
    device_name: &str,
    family: u32,
    queue: u32,
    properties: &[QueueFamilyCapabilities],
) -> Result<(), Unsupported> {
    let Some(properties) = properties.get(family as usize) else {
        return Err(unsupported(format!(
            "physical device {device_name:?} recorded logical video queue family {family}, but only {} families were reported",
            properties.len()
        )));
    };
    if !properties.supports_av1_decode() || queue >= properties.queue_count {
        return Err(unsupported(format!(
            "physical device {device_name:?} recorded logical video queue family {family} index {queue}, but that family reported flags {:?}, queue_count {}, and videoCodecOperations {:?}; the backend requires VIDEO_DECODE_KHR, TRANSFER, a nonzero count containing index {queue}, and DECODE_AV1",
            properties.queue_flags, properties.queue_count, properties.codec_operations
        )));
    }
    Ok(())
}

fn require_synchronization2(
    interop: &VulkanInterop,
    physical_device: vk::PhysicalDevice,
    device_name: &str,
) -> Result<(), Unsupported> {
    // SAFETY: the physical-device handle belongs to this live instance.
    let properties = unsafe {
        interop
            .instance()
            .get_physical_device_properties(physical_device)
    };
    if properties.api_version < vk::API_VERSION_1_3 {
        return Err(unsupported(format!(
            "physical device {device_name:?} reports Vulkan {}.{}.{}; this backend requires core Vulkan 1.3 because it records vkCmdPipelineBarrier2",
            vk::api_version_major(properties.api_version),
            vk::api_version_minor(properties.api_version),
            vk::api_version_patch(properties.api_version)
        )));
    }
    require_instance_proc(interop, c"vkGetPhysicalDeviceFeatures2")?;
    let mut synchronization2 = vk::PhysicalDeviceSynchronization2Features::default();
    let mut features = vk::PhysicalDeviceFeatures2 {
        p_next: std::ptr::from_mut(&mut synchronization2).cast(),
        ..Default::default()
    };
    // SAFETY: the checked feature-query procedure belongs to this instance;
    // the initialized pNext output chain remains writable and stable.
    unsafe {
        interop
            .instance()
            .get_physical_device_features2(physical_device, &mut features)
    };
    if synchronization2.synchronization2 == 0 {
        return Err(unsupported(format!(
            "physical device {device_name:?} reports synchronization2=false; Vulkan Video readback requires synchronization2 for vkCmdPipelineBarrier2"
        )));
    }
    Ok(())
}

fn query_capabilities(
    interop: &VulkanInterop,
    physical_device: vk::PhysicalDevice,
    device_name: &str,
) -> Result<
    (
        VideoCapabilities,
        vk::VideoDecodeCapabilityFlagsKHR,
        DpbLayout,
    ),
    Unsupported,
> {
    let mut av1_profile = vk::VideoDecodeAV1ProfileInfoKHR::default()
        .std_profile(StdVideoAV1Profile_STD_VIDEO_AV1_PROFILE_MAIN)
        .film_grain_support(false);
    let profile = vk::VideoProfileInfoKHR::default()
        .video_codec_operation(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
        .chroma_subsampling(vk::VideoChromaSubsamplingFlagsKHR::TYPE_420)
        .luma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .chroma_bit_depth(vk::VideoComponentBitDepthFlagsKHR::TYPE_8)
        .push_next(&mut av1_profile);
    let mut decode_capabilities = vk::VideoDecodeCapabilitiesKHR::default();
    let mut av1_capabilities = vk::VideoDecodeAV1CapabilitiesKHR {
        p_next: (&mut decode_capabilities as *mut vk::VideoDecodeCapabilitiesKHR<'_>).cast(),
        ..Default::default()
    };
    let mut capabilities = vk::VideoCapabilitiesKHR {
        p_next: (&mut av1_capabilities as *mut vk::VideoDecodeAV1CapabilitiesKHR<'_>).cast(),
        ..Default::default()
    };
    let loader = ash::khr::video_queue::Instance::new(interop.entry(), interop.instance());
    // SAFETY: the profile pNext chain and writable capability chain remain
    // alive for the call, and the proc address was checked before loading.
    let result = unsafe {
        (loader.fp().get_physical_device_video_capabilities_khr)(
            physical_device,
            &profile,
            &mut capabilities,
        )
    };
    if result != vk::Result::SUCCESS {
        return Err(unsupported(format!(
            "physical device {device_name:?} rejected AV1 Main 8-bit 4:2:0 in vkGetPhysicalDeviceVideoCapabilitiesKHR: {result:?}"
        )));
    }
    let dpb_layout = DpbLayout::from_capabilities(capabilities.flags);
    let copied = VideoCapabilities {
        min_bitstream_size_alignment: capabilities.min_bitstream_buffer_size_alignment.max(1),
        min_coded_extent: capabilities.min_coded_extent,
        max_coded_extent: capabilities.max_coded_extent,
        max_dpb_slots: capabilities.max_dpb_slots,
        max_active_reference_pictures: capabilities.max_active_reference_pictures,
        max_level: av1_capabilities.max_level,
        std_header_version: capabilities.std_header_version,
    };
    Ok((copied, decode_capabilities.flags, dpb_layout))
}

fn require_instance_proc(interop: &VulkanInterop, name: &CStr) -> Result<(), Unsupported> {
    // SAFETY: querying a procedure address does not invoke it; the instance is
    // live and `name` is NUL terminated.
    let present = unsafe {
        interop
            .entry()
            .get_instance_proc_addr(interop.instance().handle(), name.as_ptr())
            .is_some()
    };
    if present {
        Ok(())
    } else {
        Err(unsupported(format!(
            "Vulkan instance advertises video support but returned no {name:?} procedure address"
        )))
    }
}

fn require_device_procs(interop: &VulkanInterop, device_name: &str) -> Result<(), Unsupported> {
    const NAMES: [&CStr; 12] = [
        c"vkCreateVideoSessionKHR",
        c"vkDestroyVideoSessionKHR",
        c"vkGetVideoSessionMemoryRequirementsKHR",
        c"vkBindVideoSessionMemoryKHR",
        c"vkCreateVideoSessionParametersKHR",
        c"vkDestroyVideoSessionParametersKHR",
        c"vkCmdBeginVideoCodingKHR",
        c"vkCmdEndVideoCodingKHR",
        c"vkCmdControlVideoCodingKHR",
        c"vkCmdDecodeVideoKHR",
        c"vkCmdPipelineBarrier2",
        c"vkGetDeviceQueue",
    ];
    for name in NAMES {
        // SAFETY: querying a procedure address does not invoke it; the logical
        // device is live and each static name is NUL terminated.
        let present = unsafe {
            interop
                .instance()
                .get_device_proc_addr(interop.device().handle(), name.as_ptr())
                .is_some()
        };
        if !present {
            return Err(unsupported(format!(
                "physical device {device_name:?} enabled Vulkan Video extensions, but the logical device returned no {name:?} procedure address"
            )));
        }
    }
    Ok(())
}

fn select_formats(
    interop: &VulkanInterop,
    physical_device: vk::PhysicalDevice,
    device_name: &str,
    decode_flags: vk::VideoDecodeCapabilityFlagsKHR,
) -> Result<(OutputMode, ImageFormat, ImageFormat), Unsupported> {
    let mut reported = Vec::new();
    if decode_flags.contains(vk::VideoDecodeCapabilityFlagsKHR::DPB_AND_OUTPUT_DISTINCT) {
        let outputs = query_formats(
            interop,
            physical_device,
            vk::ImageUsageFlags::VIDEO_DECODE_DST_KHR | vk::ImageUsageFlags::TRANSFER_SRC,
        )?;
        let references = query_formats(
            interop,
            physical_device,
            vk::ImageUsageFlags::VIDEO_DECODE_DPB_KHR | vk::ImageUsageFlags::TRANSFER_SRC,
        )?;
        reported.push(format!("output [{}]", format_report(&outputs)));
        reported.push(format!("reference [{}]", format_report(&references)));
        if let (Some(output), Some(reference)) = (
            preferred_420_format(&outputs),
            preferred_420_format(&references),
        ) {
            return Ok((OutputMode::Distinct, output, reference));
        }
    }
    if decode_flags.contains(vk::VideoDecodeCapabilityFlagsKHR::DPB_AND_OUTPUT_COINCIDE) {
        let combined = query_formats(
            interop,
            physical_device,
            vk::ImageUsageFlags::VIDEO_DECODE_DST_KHR
                | vk::ImageUsageFlags::VIDEO_DECODE_DPB_KHR
                | vk::ImageUsageFlags::TRANSFER_SRC,
        )?;
        reported.push(format!("combined [{}]", format_report(&combined)));
        if let Some(format) = preferred_420_format(&combined) {
            return Ok((OutputMode::Coincide, format, format));
        }
    }
    let reported = if reported.is_empty() {
        "none queried because no decode output mode was reported".to_owned()
    } else {
        reported.join("; ")
    };
    Err(unsupported(format!(
        "physical device {device_name:?} accepted AV1 Main 8-bit 4:2:0 but reported no usable identity-mapped 8-bit 4:2:0 decode format with transfer-src support and directly constructible tiling; decode flags were {decode_flags:?}; available formats/tilings/supported create flags/component mappings: {}",
        reported
    )))
}

fn query_formats(
    interop: &VulkanInterop,
    physical_device: vk::PhysicalDevice,
    usage: vk::ImageUsageFlags,
) -> Result<Vec<ImageFormat>, Unsupported> {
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
    let mut count = 0_u32;
    // SAFETY: the profile chain is alive, the count pointer is writable, and
    // the checked function address belongs to this instance.
    let first = unsafe {
        (loader.fp().get_physical_device_video_format_properties_khr)(
            physical_device,
            &format_info,
            &mut count,
            std::ptr::null_mut(),
        )
    };
    if first != vk::Result::SUCCESS {
        return Err(unsupported(format!(
            "vkGetPhysicalDeviceVideoFormatPropertiesKHR rejected usage {usage:?}: {first:?}"
        )));
    }
    for _ in 0..4 {
        let mut formats = vec![vk::VideoFormatPropertiesKHR::default(); count as usize];
        let supplied_count = formats.len();
        // SAFETY: `formats` has capacity for the count supplied to Vulkan and
        // every pointer in the profile chain remains valid for the call.
        let result = unsafe {
            (loader.fp().get_physical_device_video_format_properties_khr)(
                physical_device,
                &format_info,
                &mut count,
                formats.as_mut_ptr(),
            )
        };
        if result == vk::Result::SUCCESS {
            formats.truncate((count as usize).min(supplied_count));
            return Ok(formats.into_iter().map(ImageFormat::from).collect());
        }
        if result != vk::Result::INCOMPLETE {
            return Err(unsupported(format!(
                "vkGetPhysicalDeviceVideoFormatPropertiesKHR failed for usage {usage:?}: {result:?}"
            )));
        }
        count = 0;
        // SAFETY: an INCOMPLETE enumeration is re-counted with a null output
        // pointer while the same profile chain remains alive.
        let recount = unsafe {
            (loader.fp().get_physical_device_video_format_properties_khr)(
                physical_device,
                &format_info,
                &mut count,
                std::ptr::null_mut(),
            )
        };
        if recount != vk::Result::SUCCESS {
            return Err(unsupported(format!(
                "vkGetPhysicalDeviceVideoFormatPropertiesKHR could not recount usage {usage:?} after INCOMPLETE: {recount:?}"
            )));
        }
    }
    Err(unsupported(format!(
        "vkGetPhysicalDeviceVideoFormatPropertiesKHR remained INCOMPLETE for usage {usage:?} after four attempts"
    )))
}
