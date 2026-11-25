//! The platform audio session as the audio state reports it.

use super::AudioState;
use acacia_audio_clock::AudioSessionState;
use acacia_audio_core::AudioError;

impl AudioState {
    /// System interruption state. An active session can still have a manually
    /// paused mixer or an unavailable device; those have separate status queries.
    pub fn session_state(&self) -> AudioSessionState {
        self.clock_handle().session_state()
    }

    /// Last session or device failure; cleared by a new activation or platform transition.
    pub fn session_error(&self) -> Option<String> {
        self.clock_handle().session_error()
    }

    /// Request activation after an interruption that requires application consent.
    /// Completion arrives as `AudioNotice::SessionStateChanged`. Does not clear
    /// the application's mixer pause. Refused while the OS interruption is active.
    pub fn resume_session(&self) -> Result<(), AudioError> {
        self.clock_handle().resume_session()
    }
}
