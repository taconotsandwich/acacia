//! Per-surface streaming decode state (features `world` / `ui`).
//!
//! A [`VideoSource::Compressed`](crate::clip::VideoSource::Compressed) clip keeps
//! only its raw container bytes; its frames are decoded on demand. A
//! [`StreamState`] holds one decoder open for one presented surface and tracks the
//! single currently-presentable frame, decoding forward (or re-seeking backward)
//! to match the playback clock each tick. There is no background thread: the
//! frame matching the clock is pulled inline on the surface's update, holding only
//! the current frame (KISS; a threaded/prefetch decoder can plug into the same
//! [`VideoDecoder`] seam later if measurement calls for it).

use std::sync::Mutex;

use crate::clip::{VideoClip, VideoSource};
use crate::decode::{VideoDecoder, VideoFrame};

/// A live streaming decode position for one presented surface. Holds the decoder
/// open and the single currently-presentable frame; [`StreamState::frame_at`]
/// decodes forward (or re-seeks backward) to match the playback clock.
///
/// The decoder is behind a [`Mutex`] purely so this state is `Sync` (a
/// [`VideoDecoder`] is `Send` but not `Sync`, and an ECS resource must be both).
/// It is only ever accessed through `&mut self`, so the lock is never contended;
/// [`Mutex::get_mut`] hands out the decoder without locking.
pub struct StreamState {
    decoder: Mutex<Box<dyn VideoDecoder>>,
    current: Option<VideoFrame>,
}

impl StreamState {
    /// Build a stream for a `Compressed` clip's container bytes. Returns `None`
    /// without the `codec-ffmpeg` feature (a `Compressed` clip cannot exist then).
    #[cfg(feature = "codec-ffmpeg")]
    pub fn from_compressed(bytes: &[u8]) -> Option<StreamState> {
        let decoder = crate::decode::ffmpeg::FfmpegDecoder::from_bytes(bytes).ok()?;
        Some(StreamState {
            decoder: Mutex::new(Box::new(decoder)),
            current: None,
        })
    }

    #[cfg(not(feature = "codec-ffmpeg"))]
    pub fn from_compressed(_bytes: &[u8]) -> Option<StreamState> {
        None
    }

    /// Convenience: build a stream from a clip iff it is `Compressed`.
    pub fn for_clip(clip: &VideoClip) -> Option<StreamState> {
        match &clip.source {
            VideoSource::Compressed(bytes) => StreamState::from_compressed(bytes),
            VideoSource::Eager(_) => None,
        }
    }

    /// The frame that should be shown at `clock` seconds, decoding forward or
    /// re-seeking as needed. Holds the last frame at EOF. Decode errors yield the
    /// last good frame (this runs in the render loop and must never panic).
    pub fn frame_at(&mut self, clock: f64) -> Option<&VideoFrame> {
        // `&mut self` guarantees exclusive access, so the mutex is never
        // contended; `get_mut` avoids the lock entirely.
        let decoder = self
            .decoder
            .get_mut()
            .expect("stream decoder never poisoned");
        let reseek = match &self.current {
            Some(current) => clock < current.pts, // looped or seeked backward
            None => true,                         // first pull
        };
        if reseek && decoder.seek(clock).is_ok() {
            self.current = decoder.next_frame().ok().flatten();
        }
        while let Some(current) = &self.current {
            if current.pts + current.duration <= clock {
                match decoder.next_frame().ok().flatten() {
                    Some(frame) => self.current = Some(frame),
                    None => break, // hold the last frame at EOF
                }
            } else {
                break;
            }
        }
        self.current.as_ref()
    }

    /// The currently-held frame without advancing (for a separate upload pass).
    pub fn current(&self) -> Option<&VideoFrame> {
        self.current.as_ref()
    }
}

#[cfg(all(test, feature = "codec-ffmpeg"))]
mod tests {
    use super::*;

    const WEBM: &[u8] = include_bytes!("decode/fixtures/tiny_av1_opus.webm");

    #[test]
    fn streams_frames_to_the_clock_and_reseeks_backward() {
        let mut stream = StreamState::from_compressed(WEBM).expect("stream builds");

        // First pull at t=0 decodes the first frame (64x64).
        let first = stream.frame_at(0.0).expect("first frame");
        assert_eq!((first.width, first.height), (64, 64));
        let start_pts = first.pts;

        // Advancing the clock across the clip advances the frame (pts grows and
        // never regresses). Steps are coarse enough to cross frame boundaries and
        // long enough to run past EOF (the last frame is then held).
        let mut prev_pts = start_pts;
        let mut advanced = false;
        for i in 1..=20 {
            let clock = i as f64 * 0.02;
            if let Some(frame) = stream.frame_at(clock) {
                assert!(
                    frame.pts >= prev_pts - 1e-9,
                    "pts is monotonic as the clock advances"
                );
                if frame.pts > start_pts + 1e-6 {
                    advanced = true;
                }
                prev_pts = frame.pts;
            }
        }
        assert!(
            advanced,
            "frames advanced past the first as the clock moved"
        );

        // A backward clock re-seeks and returns the first frame again.
        let restart = stream.frame_at(0.0).expect("re-seek to start");
        assert!(
            (restart.pts - start_pts).abs() < 1e-6,
            "a backward clock re-seeks to the first frame"
        );
    }
}
