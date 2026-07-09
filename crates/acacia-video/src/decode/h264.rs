//! H.264 / AVC decoding via [openh264] (feature `codec-h264`).
//!
//! Decodes an Annex-B elementary stream to RGBA frames behind the
//! [`VideoDecoder`] seam. openh264 is loaded against the system
//! `libopenh264`. The stream carries no frame-rate metadata, so a nominal
//! [`DEFAULT_FRAME_RATE`] is assumed (the container — when one is added — would
//! supply real timing).

use openh264::decoder::Decoder;
use openh264::formats::YUVSource;
use openh264::nal_units;

use crate::decode::{VideoDecoder, VideoError, VideoFrame};

/// Assumed frame rate for a raw Annex-B stream (no timing in the bitstream).
pub const DEFAULT_FRAME_RATE: f32 = 30.0;

/// A fully-decoded H.264 clip.
pub struct H264Decoder {
    frames: Vec<VideoFrame>,
    width: u32,
    height: u32,
    frame_rate: f32,
    duration: f64,
}

impl H264Decoder {
    /// Decode an Annex-B H.264 byte stream into RGBA frames.
    pub fn new(annexb: &[u8]) -> Result<Self, VideoError> {
        let mut decoder =
            Decoder::new().map_err(|e| VideoError::Decode(format!("openh264 init: {e}")))?;
        let frame_rate = DEFAULT_FRAME_RATE;
        let dt = 1.0 / f64::from(frame_rate);

        let mut frames = Vec::new();
        let (mut width, mut height) = (0u32, 0u32);
        for nal in nal_units(annexb) {
            match decoder.decode(nal) {
                Ok(Some(yuv)) => {
                    let (w, h) = yuv.dimensions();
                    let mut rgba = vec![0u8; w * h * 4];
                    yuv.write_rgba8(&mut rgba);
                    width = w as u32;
                    height = h as u32;
                    let index = frames.len();
                    frames.push(VideoFrame {
                        rgba,
                        width,
                        height,
                        pts: index as f64 * dt,
                        duration: dt,
                    });
                }
                Ok(None) => {}
                Err(e) => return Err(VideoError::Decode(format!("openh264 decode: {e}"))),
            }
        }

        if frames.is_empty() {
            return Err(VideoError::Empty);
        }
        let duration = frames.len() as f64 * dt;
        Ok(Self {
            frames,
            width,
            height,
            frame_rate,
            duration,
        })
    }
}

impl VideoDecoder for H264Decoder {
    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    fn frame_rate(&self) -> f32 {
        self.frame_rate
    }
    fn duration(&self) -> f64 {
        self.duration
    }
    fn frame_count(&self) -> usize {
        self.frames.len()
    }
    fn frame(&self, index: usize) -> Option<&VideoFrame> {
        self.frames.get(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openh264::encoder::Encoder;
    use openh264::formats::{RgbaSliceU8, YUVBuffer};

    /// Encode `frames` solid-color RGBA frames to an Annex-B stream.
    fn encode_h264(colors: &[[u8; 3]], w: usize, h: usize) -> Vec<u8> {
        let mut encoder = Encoder::new().expect("openh264 encoder");
        let mut out = Vec::new();
        for rgb in colors {
            let mut rgba = vec![0u8; w * h * 4];
            for px in rgba.chunks_exact_mut(4) {
                px[0] = rgb[0];
                px[1] = rgb[1];
                px[2] = rgb[2];
                px[3] = 255;
            }
            let yuv = YUVBuffer::from_rgb_source(RgbaSliceU8::new(&rgba, (w, h)));
            let bitstream = encoder.encode(&yuv).expect("encode frame");
            bitstream.write_vec(&mut out);
        }
        out
    }

    #[test]
    fn decodes_encoded_stream() {
        let annexb = encode_h264(&[[200, 60, 120], [40, 180, 90], [10, 20, 220]], 64, 48);
        let decoder = H264Decoder::new(&annexb).expect("decode h264");
        assert!(decoder.frame_count() >= 1, "at least one frame decoded");
        assert_eq!(decoder.dimensions(), (64, 48));
        // The first frame is an IDR; its RGBA must be fully populated + opaque.
        let frame = decoder.frame(0).unwrap();
        assert_eq!(frame.rgba.len(), 64 * 48 * 4);
        assert_eq!(frame.rgba[3], 255);
        assert!(decoder.duration() > 0.0);
    }

    #[test]
    fn rejects_garbage() {
        assert!(H264Decoder::new(b"not an h264 stream at all").is_err());
    }
}
