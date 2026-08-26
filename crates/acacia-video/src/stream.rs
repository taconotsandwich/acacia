//! Per-surface decode state.
//!
//! Each presented surface owns one decoder worker and one current frame.
//! `PreRender` only uploads a ready frame. Which backend decodes is not this
//! module's business: it drives whatever [`VideoDecoder`] the clip opened.

use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;

use crate::clip::VideoClip;
use crate::decode::registry::Selection;
use crate::decode::{VideoDecoder, VideoError, VideoFrame};

const REQUEST_QUEUE_CAPACITY: usize = 1;
const DECODED_QUEUE_CAPACITY: usize = 2;

/// Live decode position for one presented surface.
pub struct StreamState {
    requests: Option<mpsc::SyncSender<FrameRequest>>,
    responses: Option<Mutex<mpsc::Receiver<DecodeResponse>>>,
    worker: Option<JoinHandle<()>>,
    clip: Arc<VideoClip>,
    current: Option<VideoFrame>,
    revision: u64,
    next_sequence: u64,
    generation: u64,
    requested_clock: Option<f64>,
    pending_request: Option<FrameRequest>,
    selection: Selection,
}

struct DecoderPosition {
    decoder: Box<dyn VideoDecoder>,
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

#[derive(Clone, Copy)]
struct FrameRequest {
    sequence: u64,
    generation: u64,
    clock: f64,
    seek: bool,
}

struct DecodeResponse {
    sequence: u64,
    generation: u64,
    update: Result<DecodeUpdate, VideoError>,
}

impl StreamState {
    pub fn for_clip(clip: Arc<VideoClip>) -> Result<Self, VideoError> {
        let (decoder, selection) = clip.open_decoder()?;
        let decoder = DecoderPosition {
            decoder,
            current: None,
        };
        let (request_tx, request_rx) = mpsc::sync_channel(REQUEST_QUEUE_CAPACITY);
        // Every response owns at most one decoded frame, so this capacity bounds
        // both queued frame count and queued pixel bytes while the caller stalls.
        let (response_tx, response_rx) = mpsc::sync_channel(DECODED_QUEUE_CAPACITY);
        let worker = std::thread::Builder::new()
            .name("acacia-video-decode".to_string())
            .spawn(move || decode_worker(decoder, request_rx, response_tx))
            .map_err(|error| VideoError::Decode(format!("spawn decoder worker: {error}")))?;
        Ok(Self {
            requests: Some(request_tx),
            responses: Some(Mutex::new(response_rx)),
            worker: Some(worker),
            clip,
            current: None,
            revision: 0,
            next_sequence: 0,
            generation: 0,
            requested_clock: None,
            pending_request: None,
            selection,
        })
    }

    /// Which backend decodes this surface, and what the others said.
    ///
    /// Per device rather than per build, so it belongs to the live stream
    /// rather than to the clip.
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// Advance to the frame covering `clock`, blocking until that frame is
    /// decoded. Backward movement seeks first.
    ///
    /// Tests only. Presenters drive playback through [`Self::poll_frame`] /
    /// [`Self::seek_frame`], which never stall the caller on the decode
    /// worker; this exists so tests can assert on a settled frame without
    /// spinning the system. Un-gate it deliberately if tooling ever needs a
    /// synchronous pull -- do not make it public.
    #[cfg(test)]
    pub(crate) fn frame_at_blocking(
        &mut self,
        clock: f64,
    ) -> Result<Option<&VideoFrame>, VideoError> {
        let target = self.poll_frame(clock)?;
        while self.next_response()? != target {
            self.flush_pending_request()?;
        }
        Ok(self.current.as_ref())
    }

    pub(crate) fn poll_frame(&mut self, clock: f64) -> Result<u64, VideoError> {
        let seek = self
            .requested_clock
            .is_some_and(|requested| clock < requested);
        self.request_frame(clock, seek)
    }

    pub(crate) fn seek_frame(&mut self, clock: f64) -> Result<u64, VideoError> {
        self.request_frame(clock, true)
    }

    fn request_frame(&mut self, clock: f64, seek: bool) -> Result<u64, VideoError> {
        if !clock.is_finite() {
            return Err(VideoError::Decode("playback clock must be finite".into()));
        }
        if seek {
            self.generation = self.generation.wrapping_add(1);
            self.current = None;
        }
        self.drain_responses()?;
        self.next_sequence = self.next_sequence.wrapping_add(1).max(1);
        let mut request = FrameRequest {
            sequence: self.next_sequence,
            generation: self.generation,
            clock: clock.max(0.0),
            seek,
        };
        if self
            .pending_request
            .is_some_and(|pending| pending.generation == request.generation && pending.seek)
        {
            request.seek = true;
        }
        self.pending_request = Some(request);
        self.requested_clock = Some(request.clock);
        self.flush_pending_request()?;
        Ok(self.next_sequence)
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

    fn drain_responses(&mut self) -> Result<(), VideoError> {
        loop {
            let response = self
                .responses
                .as_mut()
                .expect("live stream owns a response receiver")
                .get_mut()
                .expect("stream response mutex is never poisoned")
                .try_recv();
            match response {
                Ok(response) => {
                    self.apply_response(response)?;
                }
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(VideoError::Decode("decoder worker stopped".into()))
                }
            }
        }
    }

    #[cfg(test)]
    fn next_response(&mut self) -> Result<u64, VideoError> {
        self.flush_pending_request()?;
        let response = self
            .responses
            .as_mut()
            .expect("live stream owns a response receiver")
            .get_mut()
            .expect("stream response mutex is never poisoned")
            .recv()
            .map_err(|_| VideoError::Decode("decoder worker stopped".into()))?;
        self.apply_response(response)
    }

    fn apply_response(&mut self, response: DecodeResponse) -> Result<u64, VideoError> {
        let sequence = response.sequence;
        if response.generation != self.generation {
            return Ok(sequence);
        }
        match response.update {
            Ok(DecodeUpdate::Unchanged) => {}
            Ok(DecodeUpdate::Replace(frame)) => {
                set_current(&mut self.current, &mut self.revision, frame);
            }
            Err(error) => return Err(error),
        }
        Ok(sequence)
    }

    fn flush_pending_request(&mut self) -> Result<(), VideoError> {
        let Some(request) = self.pending_request.take() else {
            return Ok(());
        };
        let requests = self
            .requests
            .as_ref()
            .expect("live stream owns a request sender");
        match requests.try_send(request) {
            Ok(()) => Ok(()),
            Err(mpsc::TrySendError::Full(request)) => {
                self.pending_request = Some(request);
                Ok(())
            }
            Err(mpsc::TrySendError::Disconnected(_)) => {
                Err(VideoError::Decode("decoder worker stopped".into()))
            }
        }
    }
}

impl Drop for StreamState {
    fn drop(&mut self) {
        // Disconnect both channels before joining: the worker may be waiting
        // for a request or blocked publishing into the bounded response queue.
        drop(self.requests.take());
        drop(self.responses.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn decode_worker(
    mut decoder: DecoderPosition,
    requests: mpsc::Receiver<FrameRequest>,
    responses: mpsc::SyncSender<DecodeResponse>,
) {
    for request in requests {
        if responses
            .send(DecodeResponse {
                sequence: request.sequence,
                generation: request.generation,
                update: decoder.frame_at(request.clock, request.seek),
            })
            .is_err()
        {
            break;
        }
    }
}

impl DecoderPosition {
    fn frame_at(&mut self, clock: f64, seek: bool) -> Result<DecodeUpdate, VideoError> {
        let mut replacement = None;
        if seek {
            self.decoder.seek(clock)?;
            self.current = None;
        }
        if self.current.is_none() {
            if !seek && clock > 0.0 {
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
#[path = "tests/stream/mod.rs"]
mod tests;
