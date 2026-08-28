//! Registering the software AV1 decoder with the backend registry.
//!
//! This backend is the terminal fallback: it is always compiled in, it runs on
//! every device, and every other backend degrades to it. Its probe therefore
//! turns only on the media, never on the device -- the answers it can give are
//! "that is not AV1", "that is not a container I demux", and "that is not a
//! soundtrack I decode", each of which would be true on any machine.

use std::sync::Arc;

use super::decoder::Av1Decoder;
use crate::decode::limits;
use crate::decode::registry::{
    BackendId, DecodeBackend, DecodeOptions, DecodeRequest, Unsupported,
};
use crate::decode::{VideoDecoder, VideoError};
use crate::format::{VideoCodec, VideoContainer};
use crate::source::VideoSource;

pub struct Av1Backend;

impl DecodeBackend for Av1Backend {
    fn id(&self) -> BackendId {
        BackendId::Av1Software
    }

    fn probe(&self, request: &DecodeRequest) -> Result<(), Unsupported> {
        if request.codec != VideoCodec::Av1 {
            return Err(Unsupported::Codec(request.codec.clone()));
        }
        if !demuxable(&request.container) {
            return Err(Unsupported::Container(request.container.clone()));
        }
        if limits::resolution_exceeds(request.width, request.height) {
            return Err(Unsupported::Resolution {
                width: request.width,
                height: request.height,
                max_width: limits::MAX_WIDTH,
                max_height: limits::MAX_HEIGHT,
            });
        }
        // Only the canonical profile's soundtrack. A clip carrying anything
        // else has to reach a backend that can produce sound from it, so this
        // declines rather than plays it silently.
        if let Some(audio) = &request.audio {
            if request.decode_audio && !audio.is_playable() {
                return Err(Unsupported::AudioCodec(audio.clone()));
            }
        }
        Ok(())
    }

    fn open(
        &self,
        source: Arc<dyn VideoSource>,
        options: DecodeOptions,
    ) -> Result<Box<dyn VideoDecoder>, VideoError> {
        Av1Decoder::open(source, options.decode_audio, options.threads)
            .map(|decoder| Box::new(decoder) as Box<dyn VideoDecoder>)
    }

    /// The one backend that is always compiled in and always allowed.
    ///
    /// It answers about the media rather than the device, so wherever it
    /// declines, no other backend on that machine would have succeeded either:
    /// the hardware backends decode the same bitstream, faster.
    fn is_terminal(&self) -> bool {
        true
    }
}

/// Whether the bundled demuxer reads this container.
///
/// Matroska and WebM are one reader, and MP4 is the other. Everything else is
/// the importer's problem: the canonical profile is WebM, and a clip in any
/// other container reached the runtime without being imported.
fn demuxable(container: &VideoContainer) -> bool {
    matches!(
        container,
        VideoContainer::WebM | VideoContainer::Matroska | VideoContainer::Mp4
    )
}
