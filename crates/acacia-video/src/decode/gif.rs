//! Pure-Rust animated-GIF decoder, built on the `image` crate's `gif` codec.
//!
//! GIF is intra-only and carries no audio, which makes it an ideal first real
//! codec for the video pipeline: it decodes everywhere with no C dependencies
//! and exercises the full decode -> texture -> UI path. Every frame is decoded
//! up front into RGBA8.

use std::io::Cursor;

use image::{AnimationDecoder, ImageDecoder};

use super::{VideoDecoder, VideoError, VideoFrame};

/// Default presentation time for GIF frames that declare a zero delay. Many
/// encoders emit 0; browsers clamp such frames to ~100ms, and we match that.
const DEFAULT_FRAME_SECS: f64 = 0.1;

pub struct GifDecoder {
    frames: Vec<VideoFrame>,
    width: u32,
    height: u32,
    frame_rate: f32,
    duration: f64,
    /// Presentation-order read position for [`VideoDecoder::next_frame`].
    cursor: usize,
}

impl GifDecoder {
    /// Decode every frame of an animated GIF from its encoded bytes.
    pub fn new(bytes: &[u8]) -> Result<Self, VideoError> {
        let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes))
            .map_err(|e| VideoError::Decode(e.to_string()))?;
        let (width, height) = decoder.dimensions();

        let raw_frames = decoder
            .into_frames()
            .collect_frames()
            .map_err(|e| VideoError::Decode(e.to_string()))?;
        if raw_frames.is_empty() {
            return Err(VideoError::Empty);
        }

        let mut frames = Vec::with_capacity(raw_frames.len());
        let mut pts = 0.0f64;
        for frame in raw_frames {
            let (numer, denom) = frame.delay().numer_denom_ms();
            let mut duration = if denom == 0 {
                DEFAULT_FRAME_SECS
            } else {
                f64::from(numer) / f64::from(denom) / 1000.0
            };
            if duration <= 0.0 {
                duration = DEFAULT_FRAME_SECS;
            }

            let buffer = frame.into_buffer();
            let (fw, fh) = buffer.dimensions();
            frames.push(VideoFrame {
                rgba: buffer.into_raw(),
                width: fw,
                height: fh,
                pts,
                duration,
            });
            pts += duration;
        }

        let duration = pts;
        let frame_rate = if duration > 0.0 {
            (frames.len() as f64 / duration) as f32
        } else {
            0.0
        };

        Ok(Self {
            frames,
            width,
            height,
            frame_rate,
            duration,
            cursor: 0,
        })
    }
}

impl VideoDecoder for GifDecoder {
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

    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        let frame = self.frames.get(self.cursor).cloned();
        if frame.is_some() {
            self.cursor += 1;
        }
        Ok(frame)
    }

    fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        self.cursor = super::frame_index_at(&self.frames, time);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};

    /// A 4x4, two-frame animated GIF (solid red then solid blue, 100ms each),
    /// produced with the `image` GIF encoder so the test owns no external
    /// fixture and round-trips through the same library.
    fn tiny_gif() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut bytes);
            encoder.set_repeat(Repeat::Infinite).unwrap();
            for color in [Rgba([255, 0, 0, 255]), Rgba([0, 0, 255, 255])] {
                let image = RgbaImage::from_pixel(4, 4, color);
                let frame = Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1));
                encoder.encode_frame(frame).unwrap();
            }
        }
        bytes
    }

    #[test]
    fn decodes_two_frames_with_timing() {
        let mut decoder = GifDecoder::new(&tiny_gif()).expect("tiny gif decodes");
        assert_eq!(decoder.dimensions(), (4, 4));
        assert_eq!(decoder.frame_count(), 2);

        let f0 = decoder.next_frame().unwrap().expect("frame 0");
        assert_eq!(f0.width, 4);
        assert_eq!(f0.height, 4);
        assert_eq!(f0.rgba.len(), 4 * 4 * 4);
        assert!((f0.pts - 0.0).abs() < 1e-9);
        assert!((f0.duration - 0.1).abs() < 1e-3);

        let f1 = decoder.next_frame().unwrap().expect("frame 1");
        assert!((f1.pts - 0.1).abs() < 1e-3);
        assert!((decoder.duration() - 0.2).abs() < 1e-3);

        // The stream is exhausted after the last frame.
        assert!(decoder.next_frame().unwrap().is_none());
    }

    #[test]
    fn seek_repositions_cursor() {
        let mut decoder = GifDecoder::new(&tiny_gif()).unwrap();
        // Seeking into the second frame's window resumes there.
        decoder.seek(0.15).unwrap();
        let f = decoder.next_frame().unwrap().expect("frame after seek");
        assert!((f.pts - 0.1).abs() < 1e-3);
        // Seeking back to the start replays from frame 0.
        decoder.seek(0.0).unwrap();
        let f0 = decoder.next_frame().unwrap().expect("frame 0");
        assert!((f0.pts - 0.0).abs() < 1e-9);
    }

    #[test]
    fn frame_index_advances_with_time() {
        let mut decoder = GifDecoder::new(&tiny_gif()).unwrap();
        let frames = decoder.collect_frames().unwrap();
        assert_eq!(super::super::frame_index_at(&frames, 0.0), 0);
        assert_eq!(super::super::frame_index_at(&frames, 0.05), 0);
        assert_eq!(super::super::frame_index_at(&frames, 0.15), 1);
        // Past the end clamps to the last frame.
        assert_eq!(super::super::frame_index_at(&frames, 99.0), 1);
    }

    #[test]
    fn rejects_garbage() {
        assert!(GifDecoder::new(b"not a gif at all").is_err());
    }
}
