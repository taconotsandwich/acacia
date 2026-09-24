//! The permission the unit tests steer.

use super::AudioInputPermission;
use crate::AudioError;

/// Starts granted, so the input tests that open a device keep reaching the
/// host; a test that wants another answer sets it with `answer`.
#[derive(Debug)]
pub(in crate::input) struct Permission {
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
    pub(in crate::input) fn poll(&mut self) -> Result<AudioInputPermission, String> {
        Ok(self.state)
    }

    pub(in crate::input) fn request(&mut self) -> Result<(), AudioError> {
        match self.state {
            AudioInputPermission::Granted | AudioInputPermission::Pending => Ok(()),
            AudioInputPermission::Denied => {
                Err(AudioError::InputPermission(AudioInputPermission::Denied))
            }
            AudioInputPermission::Undetermined => {
                self.state = AudioInputPermission::Pending;
                self.requests += 1;
                Ok(())
            }
        }
    }

    /// What the platform would hold from now on.
    pub(in crate::input) fn answer(&mut self, state: AudioInputPermission) {
        self.state = state;
    }

    /// How many times the user was asked.
    pub(in crate::input) fn requests(&self) -> u32 {
        self.requests
    }
}
