//! The voice a PCM stream plays on, as a script handle.

use acacia_audio_pcm::engine::pcm_stream_voice;
use acacia_audio_pcm::push::AudioPcmStream;

use super::AudioVoice;
use super::sealed::Sealed;

impl Sealed for AudioPcmStream {}

/// The voice of an [`AudioPcmStream`], the Rust twin of C#
/// `AudioPcmStream.Voice`.
pub trait AudioPcmStreamScriptExt: Sealed {
    /// The voice this stream plays on.
    fn voice(&self) -> AudioVoice;
}

impl AudioPcmStreamScriptExt for AudioPcmStream {
    fn voice(&self) -> AudioVoice {
        AudioVoice::of(pcm_stream_voice(self))
    }
}
