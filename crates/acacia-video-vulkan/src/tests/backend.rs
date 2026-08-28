use std::ffi::CStr;
use std::sync::{Arc, OnceLock};

use acacia_gpu::{GpuDevice, VulkanInterop};
use acacia_video::decode::av1::Av1Backend;
use acacia_video::decode::registry::{
    BackendId, BackendPolicy, BackendRegistry, DeclineReason, DecodeBackend, DecodeOptions,
    DecodeRequest, SelectionError, Unsupported,
};
use acacia_video::decode::{FramePayload, VideoDecoder, VideoError, VideoFrame};
use acacia_video::{Demuxer, MemorySource, VideoCodec};
use ash::vk;
use ash::vk::native::StdVideoAV1Profile_STD_VIDEO_AV1_PROFILE_MAIN;

use crate::probe::DpbLayout;
use crate::VulkanBackend;

const WEBM: &[u8] = include_bytes!("../../../acacia-video/src/decode/fixtures/tiny_av1_opus.webm");
const MP4: &[u8] = include_bytes!("../../../acacia-video/src/decode/fixtures/tiny_av1_aac.mp4");

static DEVICE: OnceLock<GpuDevice> = OnceLock::new();

fn device() -> &'static GpuDevice {
    DEVICE.get_or_init(|| GpuDevice::new(None).expect("the test machine opens its renderer GPU"))
}

/// Say out loud which adapter the renderer picked and whether it can decode
/// AV1, so a run that took the no-hardware path is legible as unrun evidence
/// rather than reading as a passing hardware test.
fn report_host(test: &str, expected_layout: Option<DpbLayout>, selected_layout: Option<DpbLayout>) {
    let adapter = device().adapter_info();
    eprintln!(
        "{test}: adapter '{}' class {:?}, AV1 decode capability {}; expected DPB layout {}, selected DPB layout {}",
        adapter.name,
        adapter.device_class,
        if expected_layout.is_some() {
            "present, exercising the hardware path"
        } else {
            "absent, exercising the decline path"
        },
        layout_answer(expected_layout),
        layout_answer(selected_layout),
    );
}

fn layout_answer(layout: Option<DpbLayout>) -> String {
    layout.map_or_else(|| "none".to_owned(), |layout| layout.to_string())
}

fn request(bytes: &'static [u8], decode_audio: bool) -> DecodeRequest {
    let demuxer = Demuxer::open(MemorySource::new(bytes), Arc::default())
        .expect("the checked-in fixture demuxes");
    let track = demuxer.video();
    let request = DecodeRequest::new(
        VideoCodec::Av1,
        demuxer.container().clone(),
        track.width,
        track.height,
    );
    if decode_audio {
        request.with_audio(demuxer.audio().map(|track| track.metadata.codec.clone()))
    } else {
        request
    }
}

fn assert_device_reason_names_the_failed_check(reason: &str) {
    assert!(
        !reason.contains("SEPARATE_REFERENCE_IMAGES"),
        "optional separate-reference-images capability was treated as a disqualifier: {reason}"
    );
    let named_checks = [
        "Vulkan instance",
        "could not enumerate extensions",
        "VK_KHR_video_queue",
        "VK_KHR_video_decode_queue",
        "VK_KHR_video_decode_av1",
        "VK_QUEUE_VIDEO_DECODE_BIT_KHR",
        "AV1 Main 8-bit 4:2:0",
        "core Vulkan 1.3",
        "synchronization2",
        "logical device",
        "video queue",
        "maxDpbSlots",
        "format",
        "procedure address",
    ];
    if reason.contains("missing extension") || reason.contains("did not enable") {
        assert!(
            [
                "VK_KHR_video_queue",
                "VK_KHR_video_decode_queue",
                "VK_KHR_video_decode_av1",
            ]
            .iter()
            .any(|extension| reason.contains(extension)),
            "extension decline did not name the missing Vulkan extension: {reason}"
        );
    }
    assert!(
        named_checks.iter().any(|name| reason.contains(name)),
        "device decline did not name the failed Vulkan check: {reason}"
    );
}

fn physical_device_dpb_layout(device: &GpuDevice) -> Option<DpbLayout> {
    let interop = device.vulkan_interop()?;
    let instance = interop.instance();
    let physical_device = interop.physical_device();
    // SAFETY: the physical-device handle belongs to the renderer's live instance.
    let properties = unsafe { instance.get_physical_device_properties(physical_device) };
    if properties.api_version < vk::API_VERSION_1_3 {
        return None;
    }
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
        || capabilities.max_dpb_slots < 9
        || capabilities.max_active_reference_pictures < 7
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
    (distinct || coincide).then_some(dpb_layout)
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

#[test]
fn the_probe_accepts_supported_hardware_or_names_the_missing_vulkan_capability() {
    let backend = VulkanBackend::new(device());
    let expected_layout = physical_device_dpb_layout(device());
    let selected_layout = backend.selected_dpb_layout();
    report_host("probe", expected_layout, selected_layout);
    match (expected_layout, backend.probe(&request(WEBM, true))) {
        (Some(expected_layout), Ok(())) => {
            assert_eq!(backend.id(), BackendId::Vulkan);
            assert_eq!(selected_layout, Some(expected_layout));
        }
        (Some(_), Err(reason)) => {
            panic!("physical device accepts AV1 Main 8-bit 4:2:0 but probe declined: {reason}")
        }
        (None, Err(Unsupported::NoDeviceSupport(reason))) => {
            eprintln!("probe: declined because {reason}");
            assert_device_reason_names_the_failed_check(&reason);
        }
        (None, Err(other)) => panic!("the AV1 fixture reached a non-device decline: {other}"),
        (None, Ok(())) => panic!("probe accepted without physical AV1 Main capability"),
    }
}

#[test]
fn decoding_is_complete_on_supported_hardware_and_open_declines_cleanly_without_it() {
    let backend = Arc::new(VulkanBackend::new(device()));
    let expected_layout = physical_device_dpb_layout(device());
    let selected_layout = backend.selected_dpb_layout();
    report_host("decode", expected_layout, selected_layout);
    for (fixture, bytes, decode_audio) in [("WEBM", WEBM, true), ("MP4", MP4, false)] {
        let request = request(bytes, decode_audio);
        match (expected_layout, backend.probe(&request)) {
            (Some(expected_layout), Ok(())) => {
                assert_eq!(selected_layout, Some(expected_layout));
                assert_fixture_matches_software(Arc::clone(&backend), fixture, bytes, request);
            }
            (Some(_), Err(reason)) => {
                panic!("physical device accepts AV1 Main 8-bit 4:2:0 but probe declined: {reason}")
            }
            (None, Err(Unsupported::NoDeviceSupport(reason))) => {
                eprintln!("decode: declined because {reason}");
                assert_device_reason_names_the_failed_check(&reason);
                assert_absent_device_declines_without_opening_source(
                    Arc::clone(&backend),
                    bytes,
                    request,
                    &reason,
                );
            }
            (None, Err(other)) => {
                panic!("the AV1 fixture reached a non-device decline: {other}")
            }
            (None, Ok(())) => panic!("probe accepted without physical AV1 Main capability"),
        }
    }
}

fn assert_absent_device_declines_without_opening_source(
    backend: Arc<VulkanBackend>,
    bytes: &'static [u8],
    request: DecodeRequest,
    expected_reason: &str,
) {
    let mut options = DecodeOptions::default();
    options.decode_audio = request.decode_audio;
    match backend.open(MemorySource::new(&[][..]), options) {
        Err(VideoError::Unsupported(reason)) => {
            assert!(reason.contains(expected_reason));
        }
        Err(other) => panic!("absent Vulkan device returned the wrong open error: {other}"),
        Ok(_) => panic!("absent Vulkan device unexpectedly opened an empty source"),
    }

    let registry = forced_registry(backend);
    match registry.open(&request, MemorySource::new(bytes), options) {
        Err(SelectionError::NoBackend(declined)) => {
            assert_eq!(declined.len(), 2);
            assert_eq!(declined[0].backend, BackendId::Vulkan);
            match &declined[0].reason {
                DeclineReason::Probe(Unsupported::NoDeviceSupport(reason)) => {
                    assert_eq!(reason, expected_reason);
                }
                other => panic!("forced Vulkan open declined for the wrong reason: {other}"),
            }
            assert_eq!(declined[1].backend, BackendId::Av1Software);
            assert_eq!(
                declined[1].reason,
                DeclineReason::Probe(Unsupported::Disabled)
            );
        }
        Err(other) => panic!("forced Vulkan open returned the wrong selection error: {other}"),
        Ok(_) => panic!("forced Vulkan open unexpectedly succeeded"),
    }
}

fn assert_fixture_matches_software(
    backend: Arc<VulkanBackend>,
    fixture: &str,
    bytes: &'static [u8],
    request: DecodeRequest,
) {
    let dpb_layout = backend
        .selected_dpb_layout()
        .expect("supported Vulkan hardware selected a DPB layout");
    let mut options = DecodeOptions::default();
    options.decode_audio = request.decode_audio;
    let registry = forced_registry(backend);
    let (mut hardware, selection) = registry
        .open(&request, MemorySource::new(bytes), options)
        .expect("supported Vulkan hardware opens the fixture");
    assert_eq!(selection.chosen, BackendId::Vulkan);
    assert!(selection.declined.is_empty());
    assert_eq!(hardware.dimensions(), (64, 64));
    assert!((hardware.frame_rate() - 30.0).abs() < 0.001);
    assert!((hardware.duration() - 0.2).abs() < 0.001);
    assert_eq!(hardware.frame_count(), None);
    assert_eq!(hardware.codec(), VideoCodec::Av1);
    assert_eq!(hardware.container(), request.container);
    assert!(hardware.interrupt_handle().is_some());
    assert_eq!(hardware.audio_metadata(), request_audio_metadata(bytes));
    if request.decode_audio {
        let audio = hardware.audio().expect("Opus audio was requested");
        assert!(!audio.samples.is_empty());
        assert_eq!(audio.sample_rate, 48_000);
        assert_eq!(audio.channels, 2);
    } else {
        assert!(hardware.audio().is_none());
    }

    let mut software = Av1Backend
        .open(MemorySource::new(bytes), options)
        .expect("software reference decoder opens the fixture");
    let hardware_frames = decode_all(hardware.as_mut());
    let software_frames = decode_all(software.as_mut());
    assert_eq!(hardware_frames.len(), 6);
    assert_eq!(hardware_frames.len(), software_frames.len());
    for (hardware, software) in hardware_frames.iter().zip(&software_frames) {
        assert_frames_equal(hardware, software);
    }
    assert!(hardware
        .next_frame()
        .expect("repeated EOF succeeds")
        .is_none());
    assert!(hardware
        .next_frame()
        .expect("repeated EOF succeeds")
        .is_none());

    let seek_time = 0.11;
    hardware
        .seek(seek_time)
        .expect("seek resets Vulkan decode state");
    let covering = hardware
        .next_frame()
        .expect("decode after seek succeeds")
        .expect("the fixture has a frame covering the seek time");
    software
        .seek(seek_time)
        .expect("rav1d reference seeks to the same time");
    let reference = software
        .next_frame()
        .expect("rav1d decode after seek succeeds")
        .expect("the rav1d fixture has a frame covering the seek time");
    assert_frames_equal(&covering, &reference);
    assert!(covering.pts <= seek_time);
    assert!(covering.pts + covering.duration > seek_time);
    // Both comparisons are exact, so a passing run is a measurement: this
    // hardware produced no differing sample against the rav1d reference. A
    // backend that legitimately differs -- film grain synthesis or loop filter
    // rounding -- would fail here and have to record its tolerance instead.
    eprintln!(
        "decode {fixture}: DPB layout {dpb_layout}; {} frames and the post-seek frame matched the rav1d reference exactly, per-plane tolerance 0",
        hardware_frames.len()
    );
}

fn forced_registry(backend: Arc<VulkanBackend>) -> BackendRegistry {
    let backends: Vec<Arc<dyn DecodeBackend>> = vec![backend, Arc::new(Av1Backend)];
    BackendRegistry::new(backends)
        .expect("Vulkan followed by software is a valid registry")
        .with_policy(BackendPolicy::default().force(BackendId::Vulkan))
}

fn request_audio_metadata(bytes: &'static [u8]) -> Option<acacia_video::VideoAudioMetadata> {
    Demuxer::open(MemorySource::new(bytes), Arc::default())
        .expect("fixture demuxes for metadata")
        .audio()
        .map(|track| track.metadata.clone())
}

fn decode_all(decoder: &mut dyn VideoDecoder) -> Vec<VideoFrame> {
    let mut frames = Vec::new();
    while let Some(frame) = decoder.next_frame().expect("fixture frame decodes") {
        frames.push(frame);
    }
    frames
}

fn assert_frames_equal(hardware: &VideoFrame, software: &VideoFrame) {
    assert_eq!(hardware.width, software.width);
    assert_eq!(hardware.height, software.height);
    assert_eq!(hardware.color, software.color);
    assert_eq!(hardware.geometry, software.geometry);
    assert!((hardware.pts - software.pts).abs() < 1e-6);
    assert!((hardware.duration - software.duration).abs() < 1e-6);
    let width = usize::try_from(hardware.width).expect("fixture width fits usize");
    let height = usize::try_from(hardware.height).expect("fixture height fits usize");
    let (hardware, software) = match (&hardware.payload, &software.payload) {
        (FramePayload::Yuv420Planar(hardware), FramePayload::Yuv420Planar(software)) => {
            (hardware, software)
        }
        _ => panic!("both AV1 backends must return planar 4:2:0"),
    };
    assert_plane_rows_equal(
        &hardware.y,
        hardware.y_stride,
        &software.y,
        software.y_stride,
        width,
        height,
    );
    let chroma_width = width.div_ceil(2);
    let chroma_height = height.div_ceil(2);
    assert_plane_rows_equal(
        &hardware.u,
        hardware.uv_stride,
        &software.u,
        software.uv_stride,
        chroma_width,
        chroma_height,
    );
    assert_plane_rows_equal(
        &hardware.v,
        hardware.uv_stride,
        &software.v,
        software.uv_stride,
        chroma_width,
        chroma_height,
    );
}

fn assert_plane_rows_equal(
    left: &[u8],
    left_stride: usize,
    right: &[u8],
    right_stride: usize,
    width: usize,
    height: usize,
) {
    for row in 0..height {
        let left_start = row * left_stride;
        let right_start = row * right_stride;
        assert_eq!(
            &left[left_start..left_start + width],
            &right[right_start..right_start + width]
        );
    }
}
