//! Per-surface decode state, and the seek contract the presenter observes.
//!
//! Each presented surface owns one decoder worker and one current frame.
//! `PreRender` only uploads a ready frame. Which backend decodes is not this
//! module's business: it drives whatever [`VideoDecoder`] the clip opened.
//!
//! # Seeking
//!
//! - **A seek names a time, and lands on the frame covering it.** There is no
//!   exact-time mode: a frame occupies an interval, so the frame whose interval
//!   contains the target is the frame at that target. Asking for 0.11 s of a
//!   30 fps clip shows the frame that started at 0.1 s, which is what is on
//!   screen at 0.11 s during ordinary playback.
//! - **The picture survives the seek.** The frame from before a seek is held
//!   until the seek's own frame lands, so a surface being scrubbed shows the
//!   old position rather than going blank -- decode-forward from a keyframe
//!   takes as long as it takes, and blanking for the whole of it is worse than
//!   a stale frame for the same span. [`StreamState::settled`] is what tells
//!   the two apart, and it is what a seek's completion is reported from.
//! - **A seek completes when its own frame is presentable**, not when the
//!   request was accepted and not when the clock moved. Until then the surface
//!   is repositioning rather than stalled.
//! - **Successive seeks collapse.** Each one bumps a generation that voids
//!   every response still in flight, so a scrub bar moved every frame costs one
//!   decode per frame that the worker actually starts, never a queue of them.
//! - **Seeking to exactly the duration holds the last frame.** The clock clamps
//!   into the clip, and a clip is as long as its longest track -- so a seek to
//!   the end of one whose soundtrack outlasts its picture lands past the last
//!   frame. Running out is reported by leaving the picture alone, so what is on
//!   screen is the last frame rather than nothing.
//!
//! # Frame storage
//!
//! Decoded frames are bounded **by count, not by bytes**, and that is the only
//! bound worth having: a 4K frame is 11.9 MiB of planes where a 64x64 one is
//! 6 KiB, so a byte ceiling generous enough for one document's picture refuses
//! another's outright.
//!
//! One surface holds at most five decoded frames, in three places -- the two
//! the bounded response channel accepts, the one [`StreamState::current`]
//! shows, and the two the worker owns while advancing to a target, being the
//! frame it is replacing and the one it just pulled. It cannot get further
//! ahead than that, because [`mpsc::sync_channel`] blocks the worker's send
//! rather than queueing behind it: a presenter that stops draining stops the
//! decoder instead of growing its backlog.
//!
//! Engine-wide that is [`DecodeBudget::MAX_DECODERS`] times five, since a
//! surface with no decoder holds no frames -- 40 frames, which is 119 MiB at
//! 1080p and 475 MiB at 4K. The budget is what makes it a number at all;
//! without a cap on decoders there is no cap on frames either.

use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;

use crate::clip::VideoClip;
use crate::decode::budget::{DecodeBudget, DecodeLease};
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
    /// This stream's room in its world's decode budget.
    ///
    /// Held rather than read because dropping it is what returns the room, so
    /// the reservation lasts exactly as long as the worker it paid for. Never
    /// consulted after `for_clip`: what the decoder was opened with cannot
    /// change under it.
    _lease: DecodeLease,
    /// Whether [`Self::current`] answers the position last asked for.
    ///
    /// False from the moment a seek is requested until that seek's own frame
    /// arrives. The frame is still shown in the meantime; this is the flag that
    /// stops it being mistaken for the answer.
    settled: bool,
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
    Replace(VideoFrame),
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
    pub fn for_clip(clip: Arc<VideoClip>, budget: &Arc<DecodeBudget>) -> Result<Self, VideoError> {
        // Before the decoder, not after: a decoder opened and then refused room
        // would have spawned its threads to be torn down again, which is the
        // spike the budget exists to prevent.
        let lease = budget.reserve()?;
        let (decoder, selection) = clip.open_decoder(lease.threads())?;
        let decoder = DecoderPosition {
            decoder,
            current: None,
        };
        let (request_tx, request_rx) = mpsc::sync_channel(REQUEST_QUEUE_CAPACITY);
        // Every response owns at most one decoded frame, so this capacity is
        // what bounds decoded frames in flight -- see the module's frame
        // storage note. Bounded rather than unbounded is the load-bearing
        // half: it is what makes a presenter that stops draining stop the
        // decoder rather than accumulate its output.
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
            _lease: lease,
            settled: true,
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
            // The generation is what voids the responses already in flight. The
            // frame stays: it is the wrong position now, but it is a picture,
            // and the alternative on a long-GOP clip is a black surface for
            // every frame the decode-forward takes.
            self.generation = self.generation.wrapping_add(1);
            self.settled = false;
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

    /// Whether [`Self::current`] is the frame for the position last asked for.
    ///
    /// A caller that only draws does not need this. A caller that reports a
    /// seek as finished does: during a seek `current` is the frame from before
    /// it, and calling that the answer would report completion one position
    /// early.
    pub fn settled(&self) -> bool {
        self.settled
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
            Ok(DecodeUpdate::Unchanged) => self.settled = true,
            Ok(DecodeUpdate::Replace(frame)) => {
                set_current(&mut self.current, &mut self.revision, frame);
                self.settled = true;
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
            replacement = self.take_next()?;
        } else if self.current.is_some_and(|frame| clock < frame.pts) {
            self.decoder.seek(clock)?;
            replacement = self.take_next()?;
        }

        while self
            .current
            .is_some_and(|frame| frame.pts + frame.duration <= clock)
        {
            let Some(frame) = self.take_next()? else {
                break;
            };
            replacement = Some(frame);
        }

        Ok(replacement.map_or(DecodeUpdate::Unchanged, DecodeUpdate::Replace))
    }

    /// Pull the next frame and record where it leaves the decoder.
    ///
    /// A decoder that has run out reports it by leaving the position alone,
    /// which is why this returns rather than replaces: the picture the caller
    /// holds is the last one there is, and taking it away would blank a surface
    /// seeked into the tail of a clip whose soundtrack outlasts its picture.
    fn take_next(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        let frame = self.decoder.next_frame()?;
        if let Some(frame) = frame.as_ref() {
            self.current = Some(FrameTiming {
                pts: frame.pts,
                duration: frame.duration,
            });
        }
        Ok(frame)
    }
}

/// Install a decoded frame. The picture is only ever replaced, never removed:
/// the decode side reports having nothing further as `Unchanged`.
fn set_current(current: &mut Option<VideoFrame>, revision: &mut u64, frame: VideoFrame) {
    *revision = revision.wrapping_add(1).max(1);
    *current = Some(frame);
}

#[cfg(test)]
#[path = "tests/stream/mod.rs"]
mod tests;
