//! What a decode backend has to provide.
//!
//! Two implementations exist at once by design: the editor probes, validates,
//! and renders posters through FFmpeg, while the runtime plays back through a
//! permissively licensed AV1 decoder. This trait is what they have in common,
//! and what keeps the choice out of the public asset and playback types.

use std::sync::Arc;

use super::{VideoAudioMetadata, VideoAudioTrack, VideoError, VideoFrame};
use crate::format::{VideoCodec, VideoContainer};

/// Aborts a decoder's in-flight work from another thread.
///
/// A worker blocked inside `next_frame` cannot answer a shutdown request, so
/// this is a separate handle rather than a method on the decoder: teardown
/// holds the handle while the worker holds the decoder.
///
/// Implementations are advisory and idempotent. Interrupting a decoder that is
/// idle, or already finished, does nothing.
pub trait DecodeInterrupt: Send + Sync {
    /// Ask the decoder to abandon what it is doing and fail its current call.
    fn interrupt(&self);
}

/// One decoder reading one source.
///
/// Decoders are moved onto a worker thread and driven from there, so `Send` is
/// required and `Sync` deliberately is not: exactly one thread owns a decoder
/// at a time. Anything another thread needs mid-decode goes through
/// [`VideoDecoder::interrupt_handle`].
pub trait VideoDecoder: Send {
    /// Decode the next frame in presentation order, or `None` at end of stream.
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError>;

    /// Position the decoder so the next frame covers `time`, in seconds.
    ///
    /// Implementations locate the enclosing keyframe and decode forward,
    /// discarding output, so this is bounded by the source's GOP length rather
    /// than being free.
    fn seek(&mut self, time: f64) -> Result<(), VideoError>;

    /// Coded frame size in pixels.
    fn dimensions(&self) -> (u32, u32);

    /// Nominal frames per second. Never zero, so callers may divide by it.
    fn frame_rate(&self) -> f32;

    /// Stream duration in seconds.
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
    fn interrupt_handle(&self) -> Option<Arc<dyn DecodeInterrupt>> {
        None
    }
}
