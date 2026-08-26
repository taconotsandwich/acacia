//! Registering the software AV1 decoder with the backend registry.
//!
//! This backend is the one that has to say yes wherever the codec is right,
//! because nothing else is guaranteed to exist on a given machine. Its probe
//! therefore turns only on the media, never on the device: the answers it can
//! give are "that is not AV1", "that is not a container I demux", and "that
//! is not a soundtrack I decode".

use std::sync::Arc;

use super::decoder::Av1Decoder;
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
        Av1Decoder::open(source, options.decode_audio)
            .map(|decoder| Box::new(decoder) as Box<dyn VideoDecoder>)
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
