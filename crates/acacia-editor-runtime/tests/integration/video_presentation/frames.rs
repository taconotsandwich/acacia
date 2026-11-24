//! Fixture decoding and the derived frames the presentation tests exercise.

use std::sync::Arc;

use acacia_video::{
    DecodeOptions, DecodeRequest, FramePayload, VideoClip, VideoDecoder, VideoFrame, Yuv420Planes,
    default_registry,
};

use super::harness::FIXTURE;

pub(crate) const LIMITED_RANGE: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/limited_range.webm");
pub(crate) const FULL_RANGE: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/full_range.webm");
pub(crate) const BT601_PRIMARIES: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/bt601_primaries.webm");
pub(crate) const BT709_PRIMARIES: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/bt709_primaries.webm");
pub(crate) const NON_SQUARE_PIXELS: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/non_square_pixels.webm");
pub(crate) const TEN_BIT: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/author/ten_bit_av1.webm");

/// A frame of one colour, with deliberately padded rows.
///
/// The padding carries a value that is not the picture, so a copy that took
/// the stride for the width would show it. `base` supplies the fields no test
/// varies -- `VideoFrame` is `#[non_exhaustive]`, which is the point: only a
/// decoder builds one from nothing.
pub(crate) fn flat_frame(base: &VideoFrame, luma: u8, cb: u8, cr: u8) -> VideoFrame {
    const WIDTH: u32 = 16;
    const HEIGHT: u32 = 16;
    const Y_STRIDE: usize = 24;
    const UV_STRIDE: usize = 12;
    let plane = |value: u8, stride: usize, width: usize, rows: usize| {
        let mut data = vec![0xA5; stride * rows];
        for row in 0..rows {
            data[row * stride..row * stride + width].fill(value);
        }
        data
    };
    let chroma_width = (WIDTH as usize).div_ceil(2);
    let chroma_height = (HEIGHT as usize).div_ceil(2);

    let mut frame = base.clone();
    frame.payload = FramePayload::Yuv420Planar(Yuv420Planes {
        y: plane(luma, Y_STRIDE, WIDTH as usize, HEIGHT as usize),
        u: plane(cb, UV_STRIDE, chroma_width, chroma_height),
        v: plane(cr, UV_STRIDE, chroma_width, chroma_height),
        y_stride: Y_STRIDE,
        uv_stride: UV_STRIDE,
    });
    frame.width = WIDTH;
    frame.height = HEIGHT;
    frame
}

pub(crate) fn poster() -> VideoFrame {
    VideoClip::from_bytes(FIXTURE)
        .expect("load the fixture")
        .poster_frame()
        .expect("decode the fixture's first frame")
}

/// Decode one fixture through the registry and decoder path playback opens.
pub(crate) fn decode_first_frame(bytes: &[u8]) -> VideoFrame {
    let mut decoder = open_fixture_decoder(bytes);
    decoder
        .next_frame()
        .expect("decode the fixture's first frame")
        .expect("the fixture has a frame")
}

pub(crate) fn open_fixture_decoder(bytes: &[u8]) -> Box<dyn VideoDecoder> {
    let clip = VideoClip::from_bytes(bytes).expect("load the fixture");
    let metadata = clip.metadata();
    let request = DecodeRequest::new(
        metadata.codec,
        metadata.container,
        metadata.width,
        metadata.height,
    );
    let (decoder, _) = default_registry()
        .expect("build the engine decoder registry")
        .open(
            &request,
            Arc::clone(clip.source()),
            DecodeOptions::default(),
        )
        .expect("open the fixture decoder through the engine registry");
    decoder
}

/// Preserve decoded storage and strides while exposing an odd visible width.
///
/// Every checked-in coded fixture is even-width. Trimming the decoded 64-wide
/// view to 63 without repacking keeps the decoder's row padding and 32-wide
/// chroma plane, which is the production uploader's odd-width contract.
pub(crate) fn with_odd_width(mut frame: VideoFrame) -> VideoFrame {
    assert_eq!(
        frame.width, 64,
        "the stride probe starts from a 64-wide fixture"
    );
    frame.width = 63;
    frame
}

/// A picture whose every pixel names its own position, so a transform that
/// moves the picture is visible and one that leaves it alone is too.
///
/// Luma varies and chroma does not, deliberately. The shader samples chroma
/// with linear filtering and `to_rgba8` takes the nearest texel, so a chroma
/// edge is where the two paths legitimately differ -- and this test is about
/// where a sample comes from rather than what colour it is.
pub(crate) fn ramp_frame(base: &VideoFrame, width: u32, height: u32) -> VideoFrame {
    let chroma_width = width.div_ceil(2) as usize;
    let chroma_height = height.div_ceil(2) as usize;
    let y_stride = width as usize + 8;
    let uv_stride = chroma_width + 4;
    let mut y = vec![0xA5; y_stride * height as usize];
    for row in 0..height as usize {
        for column in 0..width as usize {
            // Distinct per pixel across a 16x8 picture, and spread over the
            // legal range so no probe sits on the clamp.
            y[row * y_stride + column] = (32 + row * 16 + column * 8) as u8;
        }
    }
    let mut frame = base.clone();
    frame.payload = FramePayload::Yuv420Planar(Yuv420Planes {
        y,
        u: vec![128; uv_stride * chroma_height],
        v: vec![128; uv_stride * chroma_height],
        y_stride,
        uv_stride,
    });
    frame.width = width;
    frame.height = height;
    frame
}
