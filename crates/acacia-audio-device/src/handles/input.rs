//! The voice a microphone session plays on, as a script handle.

use acacia_audio_core::AudioError;
use acacia_audio_io::engine::{monitor_input, monitor_voice};
use acacia_audio_io::input::{AudioInputMonitorOptions, AudioInputSession};

use super::AudioVoice;
use super::sealed::Sealed;
use crate::Audio;

impl Sealed for AudioInputSession {}

/// The monitor calls of [`AudioInputSession`], the Rust twins of C#
/// `AudioInputSession.Monitor` and `MonitorVoice`.
pub trait AudioInputSessionScriptExt: Sealed {
    /// Play the microphone on a bus and return the voice, which a script
    /// controls like any other. A running monitor is replaced. The voice ends
    /// on its own when the capture stops or the device is lost.
    fn monitor(&mut self, audio: &mut Audio, options: &AudioInputMonitorOptions) -> Result<AudioVoice, AudioError>;

    /// The voice playing the microphone, while one is.
    fn monitor_voice(&self) -> Option<AudioVoice>;
}

impl AudioInputSessionScriptExt for AudioInputSession {
    fn monitor(&mut self, audio: &mut Audio, options: &AudioInputMonitorOptions) -> Result<AudioVoice, AudioError> {
        monitor_input(self, audio, options).map(AudioVoice::of)
    }

    fn monitor_voice(&self) -> Option<AudioVoice> {
        monitor_voice(self).map(AudioVoice::of)
    }
}
