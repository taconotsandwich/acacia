//! Per-surface FFmpeg decode state.
//!
//! Each presented surface owns one decoder and one current RGBA frame. Decode
//! remains synchronous in `LateUpdate`; `PreRender` only uploads a ready frame.

use std::sync::{Arc, Mutex};

use crate::clip::VideoClip;
use crate::decode::ffmpeg::FfmpegDecoder;
use crate::decode::{VideoError, VideoFrame};

/// Live FFmpeg position for one presented surface.
pub struct StreamState {
    decoder: Mutex<FfmpegDecoder>,
    clip: Arc<VideoClip>,
    current: Option<VideoFrame>,
    revision: u64,
}

impl StreamState {
    pub fn for_clip(clip: Arc<VideoClip>) -> Result<Self, VideoError> {
        Ok(Self {
            decoder: Mutex::new(clip.open_decoder()?),
            clip,
            current: None,
            revision: 0,
        })
    }

    /// Advance to the frame covering `clock`. Backward movement seeks first.
    pub fn frame_at(&mut self, clock: f64) -> Result<Option<&VideoFrame>, VideoError> {
        if !clock.is_finite() {
            return Err(VideoError::Decode("playback clock must be finite".into()));
        }
        let clock = clock.max(0.0);
        let Self {
            decoder,
            current,
            revision,
            ..
        } = self;
        let decoder = decoder
            .get_mut()
            .expect("stream decoder mutex is never poisoned");
        if current.is_none() {
            if clock > 0.0 {
                decoder.seek(clock)?;
            }
            set_current(current, revision, decoder.next_frame()?);
        } else if current.as_ref().is_some_and(|frame| clock < frame.pts) {
            decoder.seek(clock)?;
            set_current(current, revision, decoder.next_frame()?);
        }

        while current
            .as_ref()
            .is_some_and(|frame| frame.pts + frame.duration <= clock)
        {
            let Some(frame) = decoder.next_frame()? else {
                break;
            };
            set_current(current, revision, Some(frame));
        }

        Ok(current.as_ref())
    }

    pub fn current(&self) -> Option<&VideoFrame> {
        self.current.as_ref()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn matches_clip(&self, clip: &Arc<VideoClip>) -> bool {
        Arc::ptr_eq(&self.clip, clip)
    }
}

fn set_current(current: &mut Option<VideoFrame>, revision: &mut u64, frame: Option<VideoFrame>) {
    if frame.is_some() {
        *revision = revision.wrapping_add(1).max(1);
    }
    *current = frame;
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEBM: &[u8] = include_bytes!("decode/fixtures/tiny_av1_opus.webm");

    #[test]
    fn streams_to_clock_and_reseeks_backward() {
        let clip = Arc::new(VideoClip::from_bytes(WEBM).expect("clip loads"));
        let mut stream = StreamState::for_clip(clip).expect("stream opens");

        let first = stream.frame_at(0.0).expect("decode").expect("first frame");
        let first_pts = first.pts;
        let first_revision = stream.revision();

        let mut advanced = false;
        for step in 1..=20 {
            if let Some(frame) = stream.frame_at(f64::from(step) * 0.02).expect("decode") {
                advanced |= frame.pts > first_pts + 1e-6;
            }
        }
        assert!(advanced, "clock advances decoded frames");
        assert!(stream.revision() > first_revision);

        let restart = stream
            .frame_at(0.0)
            .expect("reseek")
            .expect("first frame again");
        assert!((restart.pts - first_pts).abs() < 1e-6);
    }
}
