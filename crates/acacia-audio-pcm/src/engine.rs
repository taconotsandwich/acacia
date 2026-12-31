//! How the mixer side builds a PCM stream and names its voice. Games cannot name this module.

use acacia_audio_core::AudioVoiceId;

use crate::push::{AudioPcmStream, AudioPcmStreamBackend, AudioPcmStreamCompletion};

pub fn pcm_stream_from_backend(backend: impl AudioPcmStreamBackend + 'static) -> AudioPcmStream {
    let completion = backend.completion();
    AudioPcmStream {
        backend: Box::new(backend),
        completion,
        finished: false,
    }
}

/// What tells when the voice of `stream` ended, for a watcher that outlives the
/// stream.
pub fn pcm_stream_completion(stream: &AudioPcmStream) -> AudioPcmStreamCompletion {
    stream.completion.clone()
}

/// The voice `stream` plays on.
pub fn pcm_stream_voice(stream: &AudioPcmStream) -> AudioVoiceId {
    stream.backend.voice()
}
