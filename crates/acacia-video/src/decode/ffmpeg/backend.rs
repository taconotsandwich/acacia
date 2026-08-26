//! FFmpeg as a registry backend.
//!
//! Transitional in two ways, both of which end with the crate split. It is
//! marked terminal because it is the only backend compiled in today and a
//! registry without one is not a registry; the flag moves to the software AV1
//! decoder when that lands. And it will not be in the engine at all: probe,
//! validate, poster, and transcode are editor work, and this backend goes with
//! them.

use std::sync::Arc;

use super::{FfmpegDecoder, FfmpegSource};
use crate::decode::registry::{
    BackendId, DecodeBackend, DecodeOptions, DecodeRequest, Unsupported,
};
use crate::decode::{VideoDecoder, VideoError};
use crate::source::VideoSource;

/// Opens FFmpeg decoders on behalf of the registry.
#[derive(Debug, Default)]
pub struct FfmpegBackend;

impl DecodeBackend for FfmpegBackend {
    fn id(&self) -> BackendId {
        BackendId::Ffmpeg
    }

    /// Accepts everything.
    ///
    /// Not optimism: what a given FFmpeg build decodes depends on how it was
    /// configured, and the only way to find out is to open the container. A
    /// probe that guessed would be wrong in both directions. The registry
    /// already distinguishes a decline at probe from a failure at open, so
    /// answering honestly here costs nothing but one open attempt.
    fn probe(&self, _request: &DecodeRequest) -> Result<(), Unsupported> {
        Ok(())
    }

    fn open(
        &self,
        source: Arc<dyn VideoSource>,
        options: DecodeOptions,
    ) -> Result<Box<dyn VideoDecoder>, VideoError> {
        let source = FfmpegSource::new(source)?;
        Ok(Box::new(FfmpegDecoder::from_source(
            source,
            options.decode_audio,
        )?))
    }

    fn is_terminal(&self) -> bool {
        true
    }
}
