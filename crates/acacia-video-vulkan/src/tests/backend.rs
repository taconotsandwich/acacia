use std::sync::Arc;

use acacia_gpu::GpuDevice;
use acacia_video::decode::av1::Av1Backend;
use acacia_video::decode::registry::{
    BackendId, BackendPolicy, BackendRegistry, DeclineReason, DecodeBackend, DecodeOptions, DecodeRequest,
    SelectionError, Unsupported,
};
use acacia_video::decode::{FramePayload, VideoDecoder, VideoError, VideoFrame};
use acacia_video::{Demuxer, MemorySource, VideoCodec};

use self::device::{PhysicalDeviceSupport, physical_device_support};
use super::gpu_or_skip;
use crate::VulkanBackend;
use crate::probe::DpbLayout;

mod device;

#[test]
fn the_native_decode_device_exposes_its_logical_synchronization2_command() {
    let Some(device) = gpu_or_skip() else {
        return;
    };
    let interop = device.vulkan_interop().expect("the native Vulkan device");
    if interop.queue_family_index().is_none() {
        return;
    }
    let expected = if interop.api_version() >= ash::vk::API_VERSION_1_3 {
        c"vkCmdPipelineBarrier2"
    } else {
        assert!(interop.has_device_extension(ash::khr::synchronization2::NAME));
        c"vkCmdPipelineBarrier2KHR"
    };
    assert_eq!(crate::barrier::PipelineBarrier2::command_name(&interop), Some(expected));
    // SAFETY: this read-only query borrows the retained logical device.
    let command = unsafe {
        interop
            .instance()
            .get_device_proc_addr(interop.device().handle(), expected.as_ptr())
    };
    assert!(command.is_some(), "the logical device exposes {expected:?}");
}

const TINY_WEBM: &[u8] = include_bytes!("../../../acacia-video/src/decode/fixtures/contracts/tiny_av1_opus.webm");
const TINY_MP4: &[u8] = include_bytes!("../../../acacia-video/src/decode/fixtures/contracts/tiny_av1_aac.mp4");
const HARDWARE_WEBM: &[u8] = include_bytes!("../../../acacia-video/src/decode/fixtures/hardware_decode_256.webm");

/// Say out loud which adapter the renderer picked and whether it can decode
/// AV1, so a run that took the no-hardware path is legible as unrun evidence
/// rather than reading as a passing hardware test.
fn report_host(test: &str, device: &GpuDevice, expected_layout: Option<DpbLayout>, selected_layout: Option<DpbLayout>) {
    let adapter = device.adapter_info();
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

fn request(bytes: &'static [u8], with_audio: bool) -> DecodeRequest {
    let demuxer = Demuxer::open(MemorySource::new(bytes), Arc::default()).expect("the checked-in fixture demuxes");
    let track = demuxer.video();
    let request = DecodeRequest::new(VideoCodec::Av1, demuxer.container().clone(), track.width, track.height);
    if with_audio {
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

#[test]
fn the_probe_accepts_supported_hardware_or_names_the_missing_vulkan_capability() {
    let Some(device) = gpu_or_skip() else {
        return;
    };
    let backend = VulkanBackend::new(device);
    let expected = physical_device_support(device);
    let expected_layout = expected.map(|support| support.dpb_layout);
    let selected_layout = backend.selected_dpb_layout();
    report_host("probe", device, expected_layout, selected_layout);
    let fixture = expected.map_or(TINY_WEBM, |_| HARDWARE_WEBM);
    match (expected, backend.probe(&request(fixture, true))) {
        (Some(expected), Ok(())) => {
            assert_eq!(backend.id(), BackendId::Vulkan);
            assert_eq!(selected_layout, Some(expected.dpb_layout));
            assert_eq!(backend.selected_readback(), Some(expected.readback));
            assert_tiny_fixture_declines_below_minimum(&backend, expected);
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

/// The renderer device and what it reports for AV1 decode, for a test that
/// runs only where the `vulkan-av1-decoder` probe found the decoder: there a
/// device without it is a failure, not a skip.
fn av1_hardware() -> (&'static GpuDevice, PhysicalDeviceSupport) {
    let device = gpu_or_skip().expect("requires the vulkan-av1-decoder capability: no native Vulkan device");
    let support = physical_device_support(device).unwrap_or_else(|| {
        panic!(
            "requires the vulkan-av1-decoder capability: adapter '{}' has no AV1 Main 8-bit 4:2:0 \
             decode the backend can use",
            device.adapter_info().name
        )
    });
    (device, support)
}

#[test]
#[ignore = "requires the vulkan-av1-decoder capability"]
fn decoding_is_complete_on_supported_hardware() {
    let (device, expected) = av1_hardware();
    let backend = Arc::new(VulkanBackend::new(device));
    let selected_layout = backend.selected_dpb_layout();
    report_host("decode", device, Some(expected.dpb_layout), selected_layout);
    let request = request(HARDWARE_WEBM, true);
    assert_eq!((request.width, request.height), (256, 256));
    if let Err(reason) = backend.probe(&request) {
        panic!("physical device accepts AV1 Main 8-bit 4:2:0 but probe declined: {reason}");
    }
    assert_eq!(selected_layout, Some(expected.dpb_layout));
    assert_eq!(backend.selected_readback(), Some(expected.readback));
    eprintln!("decode: reads pictures back on {:?}", expected.readback);
    assert_fixture_matches_software(backend, "hardware WebM", HARDWARE_WEBM, request);
}

#[test]
fn open_declines_cleanly_without_device_support() {
    let Some(device) = gpu_or_skip() else {
        return;
    };
    let backend = Arc::new(VulkanBackend::new(device));
    let expected = physical_device_support(device);
    report_host(
        "decline",
        device,
        expected.map(|support| support.dpb_layout),
        backend.selected_dpb_layout(),
    );
    if expected.is_some() {
        // A device that decodes has no device decline to show;
        // `decoding_is_complete_on_supported_hardware` judges it instead.
        return;
    }

    for (fixture, bytes, with_audio) in [("tiny WebM", TINY_WEBM, true), ("tiny MP4", TINY_MP4, false)] {
        let request = request(bytes, with_audio);
        match backend.probe(&request) {
            Err(Unsupported::NoDeviceSupport(reason)) => {
                eprintln!("decode {fixture}: declined because {reason}");
                assert_device_reason_names_the_failed_check(&reason);
                assert_absent_device_declines_without_opening_source(Arc::clone(&backend), bytes, request, &reason);
            }
            Err(other) => panic!("the AV1 fixture reached a non-device decline: {other}"),
            Ok(()) => panic!("probe accepted without physical AV1 Main capability"),
        }
    }
}

#[test]
fn the_hardware_fixture_is_a_six_frame_rav1d_reference() {
    let mut software = Av1Backend
        .open(MemorySource::new(HARDWARE_WEBM), DecodeOptions::default())
        .expect("rav1d opens the hardware fixture");

    assert_eq!(software.dimensions(), (256, 256));
    assert!((software.frame_rate() - 25.0).abs() < 0.001);
    assert!((software.duration() - 0.248).abs() < 0.001);
    assert_eq!(decode_all(software.as_mut()).len(), 6);
}

fn assert_tiny_fixture_declines_below_minimum(backend: &VulkanBackend, support: PhysicalDeviceSupport) {
    if support.minimum_width <= 64 && support.minimum_height <= 64 {
        return;
    }
    let expected = format!(
        "requested coded extent 64x64 is below the device minCodedExtent {}x{}; zero dimensions are treated as unknown",
        support.minimum_width, support.minimum_height
    );
    match backend.probe(&request(TINY_WEBM, true)) {
        Err(Unsupported::NoDeviceSupport(reason)) => assert_eq!(reason, expected),
        Err(other) => panic!("the below-minimum request returned the wrong decline: {other}"),
        Ok(()) => panic!("the below-minimum 64x64 request was accepted"),
    }
    eprintln!("probe: 64x64 below-minimum decline passed: {expected}");
}

fn assert_absent_device_declines_without_opening_source(
    backend: Arc<VulkanBackend>,
    bytes: &'static [u8],
    request: DecodeRequest,
    expected_reason: &str,
) {
    let options = DecodeOptions::default();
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
            assert_eq!(declined[1].reason, DeclineReason::Probe(Unsupported::Disabled));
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
    let options = DecodeOptions::default();
    let registry = forced_registry(backend);
    let (mut hardware, selection) = registry
        .open(&request, MemorySource::new(bytes), options)
        .expect("supported Vulkan hardware opens the fixture");
    assert_eq!(selection.chosen, BackendId::Vulkan);
    assert!(selection.declined.is_empty());
    assert_eq!(hardware.dimensions(), (request.width, request.height));
    assert!((hardware.frame_rate() - 25.0).abs() < 0.001);
    assert!((hardware.duration() - 0.248).abs() < 0.001);
    assert_eq!(hardware.frame_count(), None);
    assert_eq!(hardware.codec(), VideoCodec::Av1);
    assert_eq!(hardware.container(), request.container);
    assert!(hardware.interrupt_handle().is_some());
    assert_eq!(hardware.audio_metadata(), request_audio_metadata(bytes));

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
    assert!(hardware.next_frame().expect("repeated EOF succeeds").is_none());
    assert!(hardware.next_frame().expect("repeated EOF succeeds").is_none());

    let seek_time = 0.11;
    hardware.seek(seek_time).expect("seek resets Vulkan decode state");
    let covering = hardware
        .next_frame()
        .expect("decode after seek succeeds")
        .expect("the fixture has a frame covering the seek time");
    assert!(
        matches!(covering.payload, FramePayload::GpuNv12(_)),
        "Vulkan backend must keep decoded frames on the GPU"
    );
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
    while let Some(mut frame) = decoder.next_frame().expect("fixture frame decodes") {
        let planes = frame.to_yuv420_planes().expect("decoded frame yields YUV420 planes");
        frame.payload = FramePayload::Yuv420Planar(planes);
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
    let hardware = hardware.to_yuv420_planes().expect("hardware frame planes");
    let software = software.to_yuv420_planes().expect("software frame planes");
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

#[test]
fn supported_hardware_opens_vulkan_session_and_decodes_frame() {
    let Some(device) = gpu_or_skip() else {
        return;
    };
    if physical_device_support(device).is_none() {
        return;
    }
    let backend = Arc::new(VulkanBackend::new(device));
    let mut decoder = backend
        .open(MemorySource::new(HARDWARE_WEBM), DecodeOptions::default())
        .expect("supported hardware device opens hardware fixture");
    let frame = decoder
        .next_frame()
        .expect("first hardware frame decodes")
        .expect("hardware fixture yields at least one frame");
    assert!(
        matches!(frame.payload, FramePayload::GpuNv12(_)),
        "Vulkan backend yields FramePayload::GpuNv12"
    );
}

#[test]
fn seek_after_interrupt_attributes_decode_error_to_interruption() {
    let Some(device) = gpu_or_skip() else {
        return;
    };
    if physical_device_support(device).is_none() {
        return;
    }
    let backend = Arc::new(VulkanBackend::new(device));
    let mut decoder = backend
        .open(MemorySource::new(HARDWARE_WEBM), DecodeOptions::default())
        .expect("supported hardware device opens hardware fixture");
    assert!(
        matches!(decoder.seek(f64::NAN), Err(VideoError::Decode(_))),
        "non-finite seek without an interrupt reports a decode error"
    );
    decoder
        .interrupt_handle()
        .expect("Vulkan decoder exposes an interrupt handle")
        .interrupt();
    assert!(
        matches!(decoder.seek(f64::NAN), Err(VideoError::Interrupted)),
        "non-finite seek after an interrupt attributes the failure to Interrupted"
    );
}
