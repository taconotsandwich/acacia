//! Per-surface FFmpeg decode state.
//!
//! Each presented surface owns one decoder worker and one current RGBA frame.
//! `PreRender` only uploads a ready frame.

use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;

use crate::clip::VideoClip;
use crate::decode::ffmpeg::FfmpegDecoder;
use crate::decode::{VideoError, VideoFrame};

const REQUEST_QUEUE_CAPACITY: usize = 1;
const DECODED_QUEUE_CAPACITY: usize = 2;

/// Live FFmpeg position for one presented surface.
pub struct StreamState {
    requests: mpsc::SyncSender<f64>,
    responses: Mutex<mpsc::Receiver<Result<DecodeUpdate, VideoError>>>,
    _worker: JoinHandle<()>,
    clip: Arc<VideoClip>,
    current: Option<VideoFrame>,
    revision: u64,
}

struct DecoderPosition {
    decoder: FfmpegDecoder,
    current: Option<FrameTiming>,
}

#[derive(Clone, Copy)]
struct FrameTiming {
    pts: f64,
    duration: f64,
}

enum DecodeUpdate {
    Unchanged,
    Replace(Option<VideoFrame>),
}

impl StreamState {
    pub fn for_clip(clip: Arc<VideoClip>) -> Result<Self, VideoError> {
        let decoder = DecoderPosition {
            decoder: clip.open_decoder()?,
            current: None,
        };
        let (request_tx, request_rx) = mpsc::sync_channel(REQUEST_QUEUE_CAPACITY);
        // Every response owns at most one RGBA frame, so this capacity bounds
        // both queued frame count and queued pixel bytes while the caller stalls.
        let (response_tx, response_rx) = mpsc::sync_channel(DECODED_QUEUE_CAPACITY);
        let worker = std::thread::Builder::new()
            .name("acacia-video-decode".to_string())
            .spawn(move || decode_worker(decoder, request_rx, response_tx))
            .map_err(|error| VideoError::Decode(format!("spawn decoder worker: {error}")))?;
        Ok(Self {
            requests: request_tx,
            responses: Mutex::new(response_rx),
            _worker: worker,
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
        self.requests
            .send(clock)
            .map_err(|_| VideoError::Decode("decoder worker stopped".into()))?;
        let update = self
            .responses
            .get_mut()
            .expect("stream response mutex is never poisoned")
            .recv()
            .map_err(|_| VideoError::Decode("decoder worker stopped".into()))??;
        if let DecodeUpdate::Replace(frame) = update {
            set_current(&mut self.current, &mut self.revision, frame);
        }

        Ok(self.current.as_ref())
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

fn decode_worker(
    mut decoder: DecoderPosition,
    requests: mpsc::Receiver<f64>,
    responses: mpsc::SyncSender<Result<DecodeUpdate, VideoError>>,
) {
    for clock in requests {
        if responses.send(decoder.frame_at(clock)).is_err() {
            break;
        }
    }
}

impl DecoderPosition {
    fn frame_at(&mut self, clock: f64) -> Result<DecodeUpdate, VideoError> {
        let mut replacement = None;
        if self.current.is_none() {
            if clock > 0.0 {
                self.decoder.seek(clock)?;
            }
            let frame = self.decoder.next_frame()?;
            replacement = Some(self.replace(frame));
        } else if self.current.is_some_and(|frame| clock < frame.pts) {
            self.decoder.seek(clock)?;
            let frame = self.decoder.next_frame()?;
            replacement = Some(self.replace(frame));
        }

        while self
            .current
            .is_some_and(|frame| frame.pts + frame.duration <= clock)
        {
            let Some(frame) = self.decoder.next_frame()? else {
                break;
            };
            replacement = Some(self.replace(Some(frame)));
        }

        Ok(replacement.map_or(DecodeUpdate::Unchanged, DecodeUpdate::Replace))
    }

    fn replace(&mut self, frame: Option<VideoFrame>) -> Option<VideoFrame> {
        self.current = frame.as_ref().map(|frame| FrameTiming {
            pts: frame.pts,
            duration: frame.duration,
        });
        frame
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
