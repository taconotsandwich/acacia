use acacia_video::{DecodeBackend, DecodeRequest, Unsupported, VideoAudioCodec, VideoCodec, VideoContainer};

use super::backend;
use crate::hardware::VideoToolboxBackend;

#[path = "conformance.rs"]
mod conformance;
#[path = "seek_contract.rs"]
mod seek_contract;

#[test]
fn constructor_matches_supported_target() {
    assert_eq!(
        backend(None).is_some(),
        cfg!(all(
            target_vendor = "apple",
            target_arch = "aarch64",
            not(any(target_os = "watchos", target_os = "tvos"))
        ))
    );
}

#[test]
fn probe_matches_software_media_answers_and_is_not_terminal() {
    let backend = VideoToolboxBackend(None);
    assert_eq!(
        backend.probe(&DecodeRequest::new(VideoCodec::Vp9, VideoContainer::Mp4, 64, 64,)),
        Err(Unsupported::Codec(VideoCodec::Vp9))
    );
    assert_eq!(
        backend.probe(&DecodeRequest::new(VideoCodec::Av1, VideoContainer::Ogg, 64, 64,)),
        Err(Unsupported::Container(VideoContainer::Ogg))
    );
    assert_eq!(
        backend.probe(
            &DecodeRequest::new(VideoCodec::Av1, VideoContainer::Mp4, 64, 64).with_audio(Some(VideoAudioCodec::Aac))
        ),
        Err(Unsupported::AudioCodec(VideoAudioCodec::Aac))
    );
    assert!(!backend.is_terminal());
}

#[cfg(all(
    target_vendor = "apple",
    target_arch = "aarch64",
    not(any(target_os = "watchos", target_os = "tvos"))
))]
mod apple {
    use std::path::PathBuf;
    use std::sync::Arc;

    use acacia_video::decode::av1::Av1Backend;
    use acacia_video::{
        BackendId, BackendPolicy, BackendRegistry, DeclineReason, DecodeBackend, DecodeOptions, DecodeRequest,
        FileSource, FramePayload, SelectionError, Unsupported, VideoCodec, VideoContainer, VideoDecoder, VideoFrame,
        VideoSource, Yuv420Planes,
    };

    use super::backend;

    const FRAME_COUNT: usize = 6;
    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 64;

    #[test]
    fn probe_reports_the_device_answer() {
        let backend = backend(None).expect("Apple targets carry the VideoToolbox backend");
        let result = backend.probe(&request());
        eprintln!("VideoToolbox AV1 hardware probe: {result:?}");
        assert!(matches!(result, Ok(()) | Err(Unsupported::NoDeviceSupport(_))));
        #[cfg(target_os = "macos")]
        if result.is_ok() {
            let gpu = acacia_gpu::GpuDevice::new(None).expect("Metal renderer");
            let native = super::backend(Some(&gpu)).unwrap();
            let mut decoder = native.open(fixture_source(), DecodeOptions::default()).unwrap();
            let first = decoder.next_frame().unwrap().expect("decoded picture");
            let FramePayload::GpuNv12(image) = first.payload else {
                panic!("a supported Metal decoder must publish an imported surface");
            };
            assert_eq!(image.frame.device, gpu.id());
            assert_eq!(image.consumer.latest().unwrap().texture, image.frame.texture);
        }
    }

    #[test]
    #[ignore = "requires the apple-hardware-av1-decoder capability"]
    fn decodes_the_complete_fixture_in_presentation_order() {
        let backend = hardware_backend();
        let mut decoder = backend
            .open(fixture_source(), DecodeOptions::default())
            .expect("a positive hardware probe must open a decoder");
        assert_eq!(decoder.dimensions(), (WIDTH, HEIGHT));
        assert!(decoder.interrupt_handle().is_some());

        let frames = decode_all(decoder.as_mut());
        assert_eq!(frames.len(), FRAME_COUNT);
        assert!(frames.windows(2).all(|pair| pair[0].pts <= pair[1].pts));
        assert!(
            frames
                .iter()
                .all(|frame| (frame.width, frame.height) == (WIDTH, HEIGHT))
        );
        assert!(decoder.next_frame().expect("stable end of stream").is_none());

        #[cfg(target_os = "macos")]
        {
            let gpu = acacia_gpu::GpuDevice::new(None).expect("Metal renderer");
            let backend = super::backend(Some(&gpu)).expect("hardware backend");
            let mut native = backend.open(fixture_source(), DecodeOptions::default()).unwrap();
            let imported = decode_all(native.as_mut());
            drop(native);
            assert_eq!(imported.len(), frames.len());
            for (actual, expected) in imported.iter().zip(&frames) {
                let FramePayload::GpuNv12(image) = &actual.payload else {
                    panic!("Metal playback must import the decoded NV12 surface");
                };
                assert!(image.frame.is_nv12());
                assert_eq!(actual.pts, expected.pts);
                assert_eq!(actual.color, expected.color);
                let pixels = actual
                    .to_yuv420_planes()
                    .expect("retained planes after decoder teardown");
                let reference = planes(expected);
                assert_eq!(pixels.y, reference.y);
                assert_eq!(pixels.u, reference.u);
                assert_eq!(pixels.v, reference.v);
            }
        }
    }

    #[test]
    fn forced_registry_selects_videotoolbox_without_software_fallback() {
        let videotoolbox = backend(None).expect("Apple targets carry the VideoToolbox backend");
        let probe = videotoolbox.probe(&request());
        let registry = BackendRegistry::new(vec![
            Arc::clone(&videotoolbox),
            Arc::new(Av1Backend) as Arc<dyn DecodeBackend>,
        ])
        .expect("software is the terminal backend")
        .with_policy(BackendPolicy::default().force(BackendId::VideoToolbox));
        let opened = registry.open(&request(), fixture_source(), DecodeOptions::default());

        match probe {
            Ok(()) => {
                let (mut decoder, selection) = opened.expect("a positive probe must not fall through or fail to open");
                assert_eq!(selection.chosen, BackendId::VideoToolbox);
                assert!(selection.declined.is_empty());
                assert!(decoder.next_frame().expect("hardware decode").is_some());
            }
            Err(Unsupported::NoDeviceSupport(detail)) => {
                eprintln!("VideoToolbox AV1 hardware unavailable: {detail}");
                let SelectionError::NoBackend(declined) = (match opened {
                    Ok(_) => panic!("forcing an unavailable backend selected a decoder instead of failing"),
                    Err(error) => error,
                }) else {
                    panic!("forcing the registered backend returned an unexpected error")
                };
                assert_eq!(declined.len(), 2);
                assert_eq!(declined[0].backend, BackendId::VideoToolbox);
                assert_eq!(declined[1].backend, BackendId::Av1Software);
                assert_eq!(declined[1].reason, DeclineReason::Probe(Unsupported::Disabled));
            }
            other => panic!("valid AV1 fixture request was declined unexpectedly: {other:?}"),
        }
    }

    #[test]
    #[ignore = "requires the apple-hardware-av1-decoder capability"]
    fn hardware_difference_from_software_stays_within_measured_bounds() {
        let backend = hardware_backend();
        let mut hardware = backend
            .open(fixture_source(), DecodeOptions::default())
            .expect("a positive hardware probe must open a decoder");
        let software_backend = Av1Backend;
        let mut software = software_backend
            .open(fixture_source(), DecodeOptions::default())
            .expect("software fixture decoder");
        let hardware_frames = decode_all(hardware.as_mut());
        let software_frames = decode_all(software.as_mut());
        assert_eq!(hardware_frames.len(), FRAME_COUNT);
        assert_eq!(software_frames.len(), FRAME_COUNT);

        let mut measured = [0u8; 3];
        for (hardware, software) in hardware_frames.iter().zip(&software_frames) {
            let hardware = planes(hardware);
            let software = planes(software);
            measured[0] = measured[0].max(plane_max_difference(
                &hardware.y,
                hardware.y_stride,
                &software.y,
                software.y_stride,
                WIDTH as usize,
                HEIGHT as usize,
            ));
            measured[1] = measured[1].max(plane_max_difference(
                &hardware.u,
                hardware.uv_stride,
                &software.u,
                software.uv_stride,
                WIDTH.div_ceil(2) as usize,
                HEIGHT.div_ceil(2) as usize,
            ));
            measured[2] = measured[2].max(plane_max_difference(
                &hardware.v,
                hardware.uv_stride,
                &software.v,
                software.uv_stride,
                WIDTH.div_ceil(2) as usize,
                HEIGHT.div_ceil(2) as usize,
            ));
        }
        eprintln!(
            "maximum VideoToolbox/software sample difference: Y={}, Cb={}, Cr={}",
            measured[0], measured[1], measured[2]
        );

        // This fixture measured no differing samples on the M4 backend run. The
        // comparison remains a per-plane tolerance so another backend fixture
        // can record legitimate film-grain or loop-filter differences here.
        let measured_bounds = [0, 0, 0];
        assert!(
            measured
                .iter()
                .zip(measured_bounds)
                .all(|(actual, bound)| *actual <= bound)
        );
    }

    /// The backend, for a test that runs only where the
    /// `apple-hardware-av1-decoder` probe found the decoder: there a device
    /// decline is a failure, not a skip.
    fn hardware_backend() -> Arc<dyn DecodeBackend> {
        let backend = backend(None).expect("Apple targets carry the VideoToolbox backend");
        match backend.probe(&request()) {
            Ok(()) => backend,
            Err(Unsupported::NoDeviceSupport(detail)) => panic!(
                "requires the apple-hardware-av1-decoder capability: VideoToolbox AV1 hardware \
                 unavailable: {detail}"
            ),
            other => panic!("valid AV1 fixture request was declined unexpectedly: {other:?}"),
        }
    }

    fn request() -> DecodeRequest {
        DecodeRequest::new(VideoCodec::Av1, VideoContainer::Mp4, WIDTH, HEIGHT)
    }

    fn fixture_source() -> Arc<dyn VideoSource> {
        let source = FileSource::open(&fixture_path()).expect("open checked-in AV1 fixture");
        source as Arc<dyn VideoSource>
    }

    fn fixture_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../acacia-video/src/decode/fixtures/contracts/tiny_av1_aac.mp4")
    }

    fn decode_all(decoder: &mut dyn VideoDecoder) -> Vec<VideoFrame> {
        let mut frames = Vec::new();
        while let Some(frame) = decoder.next_frame().expect("decode fixture frame") {
            frames.push(frame);
        }
        frames
    }

    fn planes(frame: &VideoFrame) -> &Yuv420Planes {
        match &frame.payload {
            FramePayload::Yuv420Planar(planes) => planes,
            _ => panic!("fixture decoder returned a non-planar payload"),
        }
    }

    fn plane_max_difference(
        left: &[u8],
        left_stride: usize,
        right: &[u8],
        right_stride: usize,
        width: usize,
        height: usize,
    ) -> u8 {
        let mut maximum = 0;
        for row in 0..height {
            let left = &left[row * left_stride..row * left_stride + width];
            let right = &right[row * right_stride..row * right_stride + width];
            for (&left, &right) in left.iter().zip(right) {
                maximum = maximum.max(left.abs_diff(right));
            }
        }
        maximum
    }
}
