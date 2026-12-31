//! How the mixer side builds a PCM stream. Games cannot name this module.

use crate::push::{AudioPcmStream, AudioPcmStreamBackend};

pub fn pcm_stream_from_backend(backend: impl AudioPcmStreamBackend + 'static) -> AudioPcmStream {
    let completion = backend.completion();
    AudioPcmStream {
        backend: Box::new(backend),
        completion,
        finished: false,
    }
}
