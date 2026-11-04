//! What the room graph publishes for a voice. The graph and its search stay on
//! the main thread; these values are all that reach the audio thread.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{AudioError, ListenerSet, MAX_LISTENERS, OcclusionParams};

/// How a voice reaches one listener when the straight line is not the way. The
/// default is no way at all: silence.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct VoicePath {
    /// The openness of the portals crossed, from 0 for no open route to 1.
    pub gain: f32,
    /// From the real source to where the listener hears it.
    pub offset: Vec3,
    /// What the route adds to this listener's path filter.
    pub occlusion: OcclusionParams,
}

/// Two losses one after the other.
pub fn accumulate(a: OcclusionParams, b: OcclusionParams) -> OcclusionParams {
    let series = |a: f32, b: f32| 1.0 - (1.0 - a) * (1.0 - b);
    OcclusionParams {
        occlusion: series(a.occlusion, b.occlusion),
        obstruction: series(a.obstruction, b.obstruction),
    }
}

/// One optional routed path per listener slot. `None` means the listener hears
/// the voice directly, so a voice with no paths renders as if rooms did not
/// exist.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct VoicePaths(pub [Option<VoicePath>; MAX_LISTENERS]);

impl VoicePaths {
    pub fn validate(&self) -> Result<(), AudioError> {
        for path in self.0.iter().flatten() {
            if !(0.0..=1.0).contains(&path.gain) || !path.offset.is_finite() {
                return Err(AudioError::InvalidParameter {
                    name: "voice path",
                    reason: "gain must be in 0..=1 and offset must be finite",
                });
            }
            path.occlusion.validate()?;
        }
        Ok(())
    }

    /// The listeners this voice renders against: a stack copy with each routed
    /// listener changed, or `None` when the real set applies untouched. Moving
    /// the listener opposite the offset puts the voice at the virtual position
    /// from its point of view, so selection, attenuation, and panning need no
    /// other change.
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
            listener.state.position -= path.offset;
            // A validated path keeps a valid listener valid.
            routed.set(index, Some(listener)).ok();
        }
        Some(routed)
    }

    /// `base` with what each route adds. A route that adds nothing leaves its
    /// slot exactly as it was.
    pub(crate) fn occlusion(
        &self,
        base: &[Option<OcclusionParams>; MAX_LISTENERS],
    ) -> [Option<OcclusionParams>; MAX_LISTENERS] {
        let mut combined = *base;
        for (slot, path) in combined.iter_mut().zip(&self.0) {
            let Some(path) = path.filter(|path| path.occlusion != OcclusionParams::default())
            else {
                continue;
            };
            *slot = Some(slot.map_or(path.occlusion, |value| accumulate(value, path.occlusion)));
        }
        combined
    }
}
