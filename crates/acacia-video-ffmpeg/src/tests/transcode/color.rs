use super::*;
use crate::transcode::{TranscodeOptions, transcode_path};
use acacia_video::{ColorMatrix, ColorRange, VideoClip};

#[test]
fn absent_pixel_descriptors_and_unspecified_yuv_keep_the_fallback_separate() {
    assert!(!is_rgb(ff::format::Pixel::None));
    for (width, height, expected) in [(64, 64, Space::SMPTE170M), (1920, 1080, Space::BT709)] {
        let mut frame = ff::frame::Video::new(ff::format::Pixel::YUV420P, width, height);
        frame.set_color_space(Space::Unspecified);
        assert_eq!(Color::from_frame(&frame).unwrap().space, expected);
        frame.set_color_space(Space::RGB);
        assert!(matches!(
            Color::from_frame(&frame),
            Err(VideoError::Unsupported(_))
        ));
    }
}

fn source(path: &std::path::Path, color: Color) {
    ff::init().unwrap();
    let encoding = super::super::Encoding {
        width: 64,
        height: 64,
        time_base: ff::Rational(1, 30),
        frame_rate: ff::Rational(30, 1),
        global_header: true,
        color,
    };
    let opened = super::super::open_encoder(encoding, 0).unwrap();
    let codec = opened.codec;
    let mut encoder = opened.encoder;
    let mut output = ff::format::output_as(path, "webm").unwrap();
    {
        let mut stream = output.add_stream(codec).unwrap();
        stream.set_time_base(encoding.time_base);
        stream.set_parameters(&encoder);
    }
    output.write_header().unwrap();
    let time_base = output.stream(0).unwrap().time_base();
    let mut frame = ff::frame::Video::new(ff::format::Pixel::YUV420P, 64, 64);
    for (plane, value) in [(0, 126), (1, 80), (2, 170)] {
        frame.data_mut(plane).fill(value);
    }
    frame.set_pts(Some(0));
    color.apply_to_frame(&mut frame);
    encoder.send_frame(&frame).unwrap();
    encoder.send_eof().unwrap();
    let mut packet = ff::Packet::empty();
    while encoder.receive_packet(&mut packet).is_ok() {
        packet.set_stream(0);
        packet.rescale_ts(encoding.time_base, time_base);
        packet.write_interleaved(&mut output).unwrap();
    }
    output.write_trailer().unwrap();
}

fn color(space: Space, range: Range) -> Color {
    Color {
        space,
        range,
        primaries: Primaries::BT709,
        transfer: TransferCharacteristic::BT709,
    }
}

#[test]
fn transcode_preserves_explicit_matrix_range_and_decoded_samples() {
    for (space, matrix) in [
        (Space::BT709, ColorMatrix::Bt709),
        (Space::SMPTE170M, ColorMatrix::Bt601),
    ] {
        for (range, expected_range) in [
            (Range::MPEG, ColorRange::Limited),
            (Range::JPEG, ColorRange::Full),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let input = directory.path().join("in.webm");
            let output = directory.path().join("out.webm");
            source(&input, color(space, range));
            transcode_path(&input, &output, &mut TranscodeOptions::default()).unwrap();
            let clip = VideoClip::from_bytes(&std::fs::read(output).unwrap()).unwrap();
            let frame = clip.poster_frame().unwrap();
            assert_eq!(frame.color.matrix, matrix);
            assert_eq!(frame.color.range, expected_range);
            let acacia_video::FramePayload::Yuv420Planar(planes) = &frame.payload else {
                panic!("planar frame");
            };
            for (actual, expected) in [(planes.y[0], 126i16), (planes.u[0], 80), (planes.v[0], 170)]
            {
                assert!(
                    (i16::from(actual) - expected).abs() <= 4,
                    "color samples changed: {actual} != {expected}"
                );
            }
        }
    }
}

#[test]
fn transcode_refuses_explicit_bt2020_instead_of_erasing_its_signal() {
    for space in [Space::BT2020NCL, Space::BT2020CL] {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("in.webm");
        let output = directory.path().join("out.webm");
        source(&input, color(space, Range::MPEG));
        let error = transcode_path(&input, &output, &mut TranscodeOptions::default()).unwrap_err();
        assert!(
            matches!(error, VideoError::Unsupported(ref message) if message.contains("matrix coefficients")),
            "{error}"
        );
    }
}

#[test]
fn rgb_conversion_uses_the_declared_output_coefficients() {
    for (rgb, yuv) in [
        ([255, 0, 0], [63, 102, 240]),
        ([0, 255, 0], [173, 42, 26]),
        ([0, 0, 255], [32, 240, 118]),
    ] {
        let mut input = ff::frame::Video::new(ff::format::Pixel::RGB24, 64, 64);
        input.set_color_space(Space::RGB);
        let stride = input.stride(0);
        for row in input.data_mut(0).chunks_mut(stride).take(64) {
            for pixel in row[..64 * 3].chunks_mut(3) {
                pixel.copy_from_slice(&rgb);
            }
        }
        let color = Color::from_frame(&input).unwrap();
        assert_eq!(color.space, Space::BT709);
        let mut scaler = ff::software::scaling::context::Context::get(
            ff::format::Pixel::RGB24,
            64,
            64,
            ff::format::Pixel::YUV420P,
            64,
            64,
            ff::software::scaling::flag::Flags::BILINEAR,
        )
        .unwrap();
        color.configure_scaler(&mut scaler, &input).unwrap();
        let mut output = ff::frame::Video::new(ff::format::Pixel::YUV420P, 64, 64);
        scaler.run(&input, &mut output).unwrap();
        for (plane, expected) in yuv.into_iter().enumerate() {
            assert!((i32::from(output.data(plane)[0]) - expected).abs() <= 1);
        }
    }
}
