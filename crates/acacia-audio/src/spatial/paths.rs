//! What the room graph publishes for a voice. The graph and its search stay on
//! the main thread; these values are all that reach the audio thread.

use serde::{Deserialize, Serialize};

use crate::{AudioError, ListenerSet, MAX_LISTENERS};

/// How a voice reaches one listener when the straight line is not the way.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VoicePath {
    /// The openness of the portals crossed, from 0 for no open route to 1.
    pub gain: f32,
}

/// One optional routed path per listener slot. `None` means the listener hears
/// the voice directly, so a voice with no paths renders as if rooms did not
/// exist.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct VoicePaths(pub [Option<VoicePath>; MAX_LISTENERS]);

impl VoicePaths {
    pub fn validate(&self) -> Result<(), AudioError> {
        if self
            .0
            .iter()
            .flatten()
            .all(|path| (0.0..=1.0).contains(&path.gain))
        {
            Ok(())
        } else {
            Err(AudioError::InvalidParameter {
                name: "voice path",
                reason: "gain must be in 0..=1",
            })
        }
    }

    /// The listeners this voice renders against: a stack copy with each routed
    /// listener changed, or `None` when the real set applies untouched.
    pub(crate) fn listeners(&self, listeners: &ListenerSet) -> Option<ListenerSet> {
        if self.0.iter().all(Option::is_none) {
            return None;
        }
        let mut routed = *listeners;
        for (index, path) in self.0.iter().enumerate() {
            let (Some(path), Some(listener)) = (path, listeners.get(index)) else {
                continue;
            };
            let mut listener = *listener;
            listener.volume *= path.gain;
            // A unit gain on a valid volume cannot make it invalid.
            routed.set(index, Some(listener)).ok();
        }
        Some(routed)
    }
}
