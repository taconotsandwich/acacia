//! The permission the unit tests steer.

use crate::input::permission::PermissionError;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioInputPermission;

/// Starts granted, so the input tests that open a device keep reaching the
/// host; a test that wants another answer sets it with `answer`.
#[derive(Debug)]
pub struct Permission {
    state: AudioInputPermission,
    requests: u32,
}

impl Default for Permission {
    fn default() -> Self {
        Self {
            state: AudioInputPermission::Granted,
            requests: 0,
        }
    }
}

impl Permission {
    pub fn poll(&mut self) -> Result<AudioInputPermission, PermissionError> {
        Ok(self.state)
    }

    pub fn request(&mut self) -> Result<(), AudioError> {
        match self.state {
            AudioInputPermission::Granted | AudioInputPermission::Pending => Ok(()),
            AudioInputPermission::Denied => Err(AudioError::InputPermission(AudioInputPermission::Denied)),
            AudioInputPermission::Undetermined => {
                self.state = AudioInputPermission::Pending;
                self.requests += 1;
                Ok(())
            }
        }
    }

    /// What the platform would hold from now on.
    pub fn answer(&mut self, state: AudioInputPermission) {
        self.state = state;
    }

    /// How many times the user was asked.
    pub fn requests(&self) -> u32 {
        self.requests
    }
}
