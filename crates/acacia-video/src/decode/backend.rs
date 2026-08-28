//! What a decode backend has to provide.
//!
//! Two implementations exist at once by design: the editor probes, validates,
//! and renders posters through FFmpeg, while the runtime plays back through a
//! permissively licensed AV1 decoder. This trait is what they have in common,
//! and what keeps the choice out of the public asset and playback types.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::{VideoAudioMetadata, VideoAudioTrack, VideoError, VideoFrame};
use crate::format::{VideoCodec, VideoContainer};

/// Coordinates cooperative interruption of media work.
///
/// A worker blocked inside `next_frame` cannot answer a shutdown request, so a
/// decoder returns a `Send + Sync` handle that teardown can hold while the
/// worker owns the decoder. Synchronous media work may instead borrow an
/// implementation and observe it on the same thread.
///
/// Implementations are advisory and idempotent. Decoder handles apply a request
/// that arrives between operations to the next operation, then acknowledge it
/// when that operation returns [`VideoError::Interrupted`] so the decoder can
/// be repositioned and used again. A synchronous run-scoped implementation may
/// instead remain set until that run ends.
pub trait DecodeInterrupt {
    /// Ask the decoder to abandon what it is doing and fail its current call.
    fn interrupt(&self);

    /// Whether interruption has been requested.
    fn is_interrupted(&self) -> bool;
}

/// The ordinary implementation of [`DecodeInterrupt`]: a flag the decoder reads
/// between units of work.
///
/// **Interruption is cooperative, so what bounds it is how often a backend
/// looks rather than anything here.** A decoder that checks once per packet
/// answers within a packet; one that checks nowhere never answers at all, which
/// is what [`VideoDecoder::interrupt_handle`] returning `None` says in advance
/// rather than leaving a caller to discover.
///
/// [`Ordering::Relaxed`] on both sides, because the flag publishes no data
/// beyond itself: a reader that misses the store on one check sees it on the
/// next, and nothing is being ordered against it.
#[derive(Debug, Default)]
pub struct InterruptFlag(AtomicBool);

impl InterruptFlag {
    /// Whether someone has asked this decoder to stop.
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Attribute an operation failure to an outstanding interrupt request.
    ///
    /// Acknowledgement clears the flag atomically. This makes interruption a
    /// boundary around one operation rather than permanent decoder state: the
    /// caller may seek and resume after observing [`VideoError::Interrupted`].
    pub fn attribute<T>(&self, result: Result<T, VideoError>) -> Result<T, VideoError> {
        match result {
            Err(_) if self.0.swap(false, Ordering::Relaxed) => Err(VideoError::Interrupted),
            other => other,
        }
    }
}

impl DecodeInterrupt for InterruptFlag {
    fn interrupt(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn is_interrupted(&self) -> bool {
        self.is_set()
    }
}

/// One decoder reading one source.
///
/// Decoders are moved onto a worker thread and driven from there, so `Send` is
/// required and `Sync` deliberately is not: exactly one thread owns a decoder
/// at a time. Anything another thread needs mid-decode goes through
/// [`VideoDecoder::interrupt_handle`].
///
/// Everything a decoder publishes about *when* a frame is shown is stated in
/// track time and has to satisfy the contract in
/// [`FrameTimeline`](super::FrameTimeline): times start at zero however the
/// container numbers them, they only ever move forward, and every frame lasts
/// a finite positive time. Backends run their raw timestamps through that type
/// rather than re-deriving the rules, so a container that times its frames
/// badly is handled once and identically everywhere.
pub trait VideoDecoder: Send {
    /// Decode the next frame in presentation order, or `None` at end of stream.
    ///
    /// **Presentation order, not decode order.** A codec that reorders --
    /// AV1's forward keyframes, H.264's B-frames -- reorders inside the
    /// decoder; nothing above this trait re-sorts, and a timestamp arriving
    /// out of order is read as a discontinuity in the container instead.
    ///
    /// At end of stream a decoder first hands over everything it still holds
    /// and then answers `None` to every later call, without erroring and
    /// without restarting.
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError>;

    /// Position the decoder so the next frame covers `time`, in seconds of
    /// track time.
    ///
    /// Implementations locate the enclosing keyframe and decode forward,
    /// discarding output, so this is bounded by the source's GOP length rather
    /// than being free. A track whose container numbers it from somewhere
    /// other than zero has the offset added back here and nowhere else.
    ///
    /// The complete presentation contract, including the duration endpoint
    /// and out-of-range behavior, is stated in [`crate::stream`].
    fn seek(&mut self, time: f64) -> Result<(), VideoError>;

    /// Coded frame size in pixels.
    fn dimensions(&self) -> (u32, u32);

    /// Nominal frames per second. Never zero, so callers may divide by it.
    fn frame_rate(&self) -> f32;

    /// Clip duration in seconds of track time.
    ///
    /// The whole clip rather than the picture alone: a soundtrack that outlasts
    /// the last frame extends this, because it is what a viewer experiences and
    /// what a transport clamps a seek against.
    fn duration(&self) -> f64;

    /// Exact frame count when the container states one.
    fn frame_count(&self) -> Option<usize>;

    /// The decoded audio track, when this decoder was opened to produce one.
    fn audio(&self) -> Option<VideoAudioTrack>;

    /// Audio stream description, available without decoding the samples.
    fn audio_metadata(&self) -> Option<VideoAudioMetadata>;

    /// The video codec, mapped out of whatever the backend calls it.
    fn codec(&self) -> VideoCodec;

    /// The container the backend opened, in the same vocabulary.
    fn container(&self) -> VideoContainer;

    /// A handle that aborts this decoder's in-flight work, if it has one.
    ///
    /// `None` means the decoder cannot be interrupted. A caller that has to
    /// bound its teardown must then treat a blocked worker as unrecoverable
    /// rather than assume its request was heard.
    fn interrupt_handle(&self) -> Option<Arc<dyn DecodeInterrupt + Send + Sync>> {
        None
    }
}
