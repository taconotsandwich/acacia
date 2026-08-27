//! The frames the tests present, and the two oracles that say which of their
//! pixels the shader and `to_rgba8` are allowed to disagree about.

use acacia_video::{FramePayload, VideoClip, VideoFrame, Yuv420Planes};

use super::harness::{planes_of, FIXTURE};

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

/// The same frame with its visible chroma replaced by two constants.
///
/// Only the visible region: the decoder's row padding stays where it lies, so
/// the luma stride still has to be honoured to find the next row and the
/// chroma planes are still the size and shape the decoder produced. Distinct
/// values for Cb and Cr so a swapped pair cannot survive.
pub(crate) fn with_flat_chroma(frame: &VideoFrame, cb: u8, cr: u8) -> VideoFrame {
    let source = planes_of(frame);
    let mut planes = source.clone();
    let chroma_width = frame.width.div_ceil(2) as usize;
    let chroma_height = frame.height.div_ceil(2) as usize;
    for row in 0..chroma_height {
        let at = row * planes.uv_stride;
        planes.u[at..at + chroma_width].fill(cb);
        planes.v[at..at + chroma_width].fill(cr);
    }
    let mut flattened = frame.clone();
    flattened.payload = FramePayload::Yuv420Planar(planes);
    flattened
}

/// Whether every chroma texel a bilinear sample at this pixel could reach
/// carries the value `to_rgba8` would have picked.
///
/// A luma-resolution pixel samples the chroma planes a quarter texel off
/// centre, so the sampler blends two neighbours; where the neighbourhood is
/// uniform that blend is the neighbour's own value and the two paths coincide.
pub(crate) fn chroma_is_locally_flat(
    planes: &Yuv420Planes,
    frame: &VideoFrame,
    x: u32,
    y: u32,
) -> bool {
    let width = i64::from(frame.width.div_ceil(2));
    let height = i64::from(frame.height.div_ceil(2));
    let (cx, cy) = (i64::from(x / 2), i64::from(y / 2));
    let at = |plane: &[u8], sx: i64, sy: i64| {
        let sx = sx.clamp(0, width - 1) as usize;
        let sy = sy.clamp(0, height - 1) as usize;
        plane[sy * planes.uv_stride + sx]
    };
    let (u, v) = (at(&planes.u, cx, cy), at(&planes.v, cx, cy));
    (-1..=1).all(|dy| {
        (-1..=1)
            .all(|dx| at(&planes.u, cx + dx, cy + dy) == u && at(&planes.v, cx + dx, cy + dy) == v)
    })
}
