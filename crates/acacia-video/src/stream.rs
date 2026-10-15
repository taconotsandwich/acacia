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
//!   frame. The decoder retains the last picture it finds while decoding to
//!   that endpoint, so it holds the actual final frame rather than whichever
//!   picture happened to precede the seek.
//! - **Seeking past the duration clamps to it.** Negative times clamp to zero,
//!   times above the clip clamp to its duration, and non-finite times are
//!   refused. The duration rule above therefore also defines every finite seek
//!   beyond the end instead of giving back an end-of-stream result.
//! - **Post-seek output starts at the landing frame and stays in presentation
//!   order.** A backend drains its codec picture buffer, in-flight work, and
//!   reorder window before decoding the new position. No frame from before the
//!   landing may cross that boundary, and subsequent timestamps never move
//!   backwards.
//! - **An interrupted seek is reusable.** Decode-forward stops with
//!   [`VideoError::Interrupted`], acknowledges that interrupt, and leaves the
//!   decoder available for a new seek rather than poisoning every later call.
//!
//! # Frame storage
//!
//! Decoded frames are bounded **by count, not by bytes**, and that is the only
//! bound worth having: a 4K frame is 11.9 MiB of planes where a 64x64 one is
//! 6 KiB, so a byte ceiling generous enough for one document's picture refuses
//! another's outright.
//!
//! Outside its backend, one surface holds at most five decoded frames -- the
//! two the bounded response channel accepts, the one [`StreamState::current`]
//! shows, and the two the worker owns while advancing to a target. It cannot
//! get further ahead than that, because [`mpsc::sync_channel`] blocks the
//! worker's send rather than queueing behind it.
//!
//! A backend's reorder window is additional and bounded by that backend.
//! VideoToolbox keeps sixteen copied pictures and may momentarily own the
//! seventeenth while selecting the earliest timestamp, so its conservative
//! per-surface bound is twenty-two owned frames. Engine-wide that is
//! [`DecodeBudget::MAX_DECODERS`] times twenty-two -- 176 frames, about 522 MiB
//! at 1080p or 2.04 GiB at 4K. Native codec working memory, including the
//! hardware DPB drained during a seek, is device-owned rather than one of these
//! published frames. The decode budget is what makes either count finite;
//! without a cap on decoders there is no engine-wide cap.
//!
//! # Shutdown
//!
//! Dropping a stream is **bounded**, and it has to be: a stream is dropped from
//! the video system, on the frame that took its surface away, so an unbounded
//! join is an unbounded hitch. The order is interrupt, disconnect, wait, walk
//! away.
//!
//! - **Interrupt first, disconnect second.** A worker inside a decode is not
//!   reading its request channel, so disconnecting alone reaches only a worker
//!   already between frames -- which is the case that was never the problem.
//!   What has to be reached is a worker part way through a decode-forward over
//!   a long GOP, and only [`DecodeInterrupt`] reaches that.
//! - **The wait is `SHUTDOWN_BUDGET`, and it is a bound rather than an
//!   expectation.** An interruptible backend has to finish the packet it is on,
//!   not the seek it was in the middle of. Most answer well under the bound;
//!   a packet in the measured tail does not, and is safely detached.
//! - **A worker that does not answer is detached, not waited for.** It owns
//!   everything it still needs, including its budget lease, so it finishes its
//!   call, finds its request channel gone, and returns. Nothing is leaked that
//!   the worker's own exit does not release.
//! - **The lease rides with the worker for exactly that reason.** Held by the
//!   stream it would return the room the moment the stream dropped, while a
//!   detached worker still ran the threads that room paid for -- so the engine
//!   would open a replacement decoder against space that is still occupied.
//! - **A backend with no interrupt handle is treated as one that cannot hear,
//!   not as one that will.** It gets the same budget and the same walk-away.
//!   FFmpeg is that backend today, deliberately and permanently: see
//!   `interrupt_handle` on its decoder.

#[cfg(test)]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::clip::VideoClip;
use crate::decode::budget::{DecodeBudget, DecodeLease};
use crate::decode::registry::Selection;
use crate::decode::{DecodeInterrupt, VideoDecoder, VideoError, VideoFrame};

const REQUEST_QUEUE_CAPACITY: usize = 1;
const DECODED_QUEUE_CAPACITY: usize = 2;

/// How long teardown waits for an interrupted worker before walking away.
///
/// This is a hitch budget, not a promise to join every interruptible worker.
/// On a 24-way RunPod, a 1080p AV1 decoder using its production share of three
/// threads joined in 37 of 40 mid-decode-forward drops: the uncapped response
/// had a 3.16 ms median and 104.63 ms maximum. That tail is the packet already
/// being decoded. Widening the budget to catch it would double the worst hitch,
/// and every deaf backend would pay the wider wait in full. At 50 ms an
/// interruptible worker pays the lesser of its response time and this budget;
/// a deaf worker pays the budget and detaches. Detachment is safe because the
/// worker owns its decoder, source, and decode-budget lease until it exits.
const SHUTDOWN_BUDGET: Duration = Duration::from_millis(50);

/// Live decode position for one presented surface.
pub struct StreamState {
    requests: Option<mpsc::SyncSender<FrameRequest>>,
    responses: Option<Mutex<mpsc::Receiver<DecodeResponse>>>,
    finished: Mutex<mpsc::Receiver<()>>,
    worker: Option<JoinHandle<()>>,
    shutdown: Arc<AtomicBool>,
    /// Pulled by teardown, if this stream's backend has one.
    ///
    /// `None` is a backend that cannot be interrupted, and it is read as one:
    /// teardown waits the same budget and then walks away, rather than
    /// assuming a request nobody could hear was heard.
    interrupt: Option<Arc<dyn DecodeInterrupt + Send + Sync>>,
    clip: Arc<VideoClip>,
    current: Option<VideoFrame>,
    revision: u64,
    next_sequence: u64,
    generation: u64,
    requested_clock: Option<f64>,
    pending_request: Option<FrameRequest>,
    #[cfg(test)]
    completed_sequence: Arc<AtomicU64>,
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
        crate::worker::reap();
        // Before the decoder, not after: a decoder opened and then refused room
        // would have spawned its threads to be torn down again, which is the
        // spike the budget exists to prevent.
        let lease = budget.reserve()?;
        let (decoder, selection) = clip.open_decoder(lease.threads())?;
        Self::over_decoder(clip, lease, decoder, selection)
    }

    /// The half of [`Self::for_clip`] after a decoder exists.
    ///
    /// Separate so tests can drive the real worker and the real teardown over a
    /// decoder that does what a test needs -- blocking where a real one would
    /// merely be slow -- rather than over a second copy of this wiring.
    fn over_decoder(
        clip: Arc<VideoClip>,
        lease: DecodeLease,
        decoder: Box<dyn VideoDecoder>,
        selection: Selection,
    ) -> Result<Self, VideoError> {
        let interrupt = decoder.interrupt_handle();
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
        let (finished_tx, finished_rx) = mpsc::channel::<()>();
        let shutdown = Arc::new(AtomicBool::new(false));
        let worker_shutdown = Arc::clone(&shutdown);
        #[cfg(test)]
        let completed_sequence = Arc::new(AtomicU64::new(0));
        #[cfg(test)]
        let worker_completed_sequence = Arc::clone(&completed_sequence);
        let worker = std::thread::Builder::new()
            .name("acacia-video-decode".to_string())
            .spawn(move || {
                // Keep this sender through decoder and lease destruction,
                // including unwind. Closing it wakes teardown without polling.
                let finished = finished_tx;
                decode_worker(
                    lease,
                    decoder,
                    request_rx,
                    response_tx,
                    worker_shutdown,
                    #[cfg(test)]
                    worker_completed_sequence,
                );
                drop(finished);
            })
            .map_err(|error| VideoError::Decode(format!("spawn decoder worker: {error}")))?;
        Ok(Self {
            requests: Some(request_tx),
            responses: Some(Mutex::new(response_rx)),
            finished: Mutex::new(finished_rx),
            worker: Some(worker),
            shutdown,
            interrupt,
            clip,
            current: None,
            revision: 0,
            next_sequence: 0,
            generation: 0,
            requested_clock: None,
            pending_request: None,
            #[cfg(test)]
            completed_sequence,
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

    #[cfg(test)]
    pub(crate) fn wait_for_latest_response(&mut self) -> Result<(), VideoError> {
        const TIMEOUT: Duration = Duration::from_secs(5);

        let target = self.next_sequence;
        if target == 0 {
            return Ok(());
        }
        let deadline = Instant::now() + TIMEOUT;
        loop {
            self.flush_pending_request()?;
            self.drain_responses()?;
            let completed = self.completed_sequence.load(Ordering::Acquire);
            if completed == target {
                // The completion store follows a successful send. Draining
                // after observing it therefore consumes that response unless
                // the first drain above already did.
                self.drain_responses()?;
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(VideoError::Decode(format!(
                    "decoder response did not quiesce: target_sequence={target} completed_sequence={completed} pending_sequence={:?} timeout_ms={}",
                    self.pending_request.map(|request| request.sequence),
                    TIMEOUT.as_millis()
                )));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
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
                    return Err(VideoError::Decode("decoder worker stopped".into()));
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
        self.shutdown.store(true, Ordering::Relaxed);
        // Asked to stop before being told there is nothing more to do: a worker
        // inside a decode is not reading its request channel, so disconnecting
        // alone reaches only a worker that is already between frames.
        if let Some(interrupt) = &self.interrupt {
            interrupt.interrupt();
        }
        drop(self.requests.take());
        let (Some(worker), Some(responses)) = (self.worker.take(), self.responses.take()) else {
            return;
        };
        let finished = self
            .finished
            .get_mut()
            .expect("worker completion mutex is not poisoned");
        if worker_finished(&worker, &responses, finished, SHUTDOWN_BUDGET) {
            let _ = worker.join();
        } else {
            // Detached rather than joined. The thread owns everything it still
            // needs -- the decoder, the source, and the budget lease -- so it
            // finishes its call, finds its request channel gone, and returns.
            crate::worker::detach(worker);
        }
    }
}

/// Drain bounded sends while waiting for actual thread completion. The sender
/// can drop before the decoder, so disconnection alone never authorizes join.
fn worker_finished(
    worker: &JoinHandle<()>,
    responses: &Mutex<mpsc::Receiver<DecodeResponse>>,
    finished: &mpsc::Receiver<()>,
    budget: Duration,
) -> bool {
    let deadline = Instant::now() + budget;
    // A poisoned lock means a panic while a response was being read, which is
    // not something to wait on.
    let Ok(responses) = responses.lock() else {
        return false;
    };
    loop {
        if worker.is_finished() {
            return true;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return false;
        }
        let interval = remaining.min(Duration::from_millis(1));
        match responses.recv_timeout(interval) {
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                // Publication ends before decoder destruction. Wait for that
                // destruction's notification, not a coalesced sleep per stream.
                let _ = finished.recv_timeout(deadline.saturating_duration_since(Instant::now()));
                // Even completion of the closure is not proof that TLS cleanup
                // has finished. Only the thread handle authorizes a join.
                return worker.is_finished();
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

fn decode_worker(
    // The stream's room in its world's decode budget. Held here rather than by
    // the stream because dropping it is what returns the room, and what the
    // room paid for is this thread's decoder and the threads it runs -- which
    // outlive the stream whenever teardown detaches. Never read: what the
    // decoder was opened with cannot change under it.
    //
    // First because parameters drop in reverse order, on return and on unwind
    // alike: declared first, it drops last, so the room comes back only once
    // the decoder is gone.
    _lease: DecodeLease,
    mut decoder: DecoderPosition,
    requests: mpsc::Receiver<FrameRequest>,
    responses: mpsc::SyncSender<DecodeResponse>,
    shutdown: Arc<AtomicBool>,
    #[cfg(test)] completed_sequence: Arc<AtomicU64>,
) {
    for request in requests {
        // Decoder interruption is acknowledged per operation. Shutdown must
        // remain terminal even after that acknowledgement clears its flag.
        if shutdown.load(Ordering::Relaxed) {
            break;
        }
        let update = decoder.frame_at(request.clock, request.seek);
        if responses
            .send(DecodeResponse {
                sequence: request.sequence,
                generation: request.generation,
                update,
            })
            .is_err()
        {
            break;
        }
        #[cfg(test)]
        completed_sequence.store(request.sequence, Ordering::Release);
    }
}

impl DecoderPosition {
    fn frame_at(&mut self, clock: f64, seek: bool) -> Result<DecodeUpdate, VideoError> {
        // Advancing a surface that has never shown a picture directly to the
        // endpoint leaves it empty. An explicit seek still asks the backend for
        // its clamped endpoint frame, and a surface with a current picture
        // decodes forward and holds the last one it finds.
        let duration = self.decoder.duration();
        if self.current.is_none()
            && !seek
            && duration.is_finite()
            && duration > 0.0
            && clock >= duration
        {
            return Ok(DecodeUpdate::Unchanged);
        }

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
pub(crate) mod tests;
