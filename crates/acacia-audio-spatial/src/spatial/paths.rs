//! What the room graph publishes for a voice. The graph and its search stay on
//! the main thread; these values are all that reach the audio thread.

use acacia_audio_core::engine::Validate;
use acacia_core::engine::ToScript;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{AudioListener, AudioOcclusion, ListenerSet, MAX_LISTENERS};
use acacia_audio_core::AudioError;

/// How a voice reaches one listener when the straight line is not the way. The
/// default is no way at all: silence.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct VoicePath {
    /// The openness of the portals crossed, from 0 for no open route to 1.
    pub gain: f32,
    /// From the real source to where the listener hears it.
    pub offset: Vec3,
    /// What the route adds to this listener's path filter.
    pub occlusion: AudioOcclusion,
}

impl VoicePath {}

/// One more way a voice reaches one listener, beside the path it renders on:
/// its own signal again, later by `delay_frames`, from where `path` puts it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct VoiceTap {
    /// Names the tap across updates, so one that moves keeps its state.
    pub id: u32,
    /// The listener slot that hears this tap.
    pub listener: u8,
    /// Its gain may pass one: a reflection's level is authored in decibels.
    pub path: VoicePath,
    pub delay_frames: u32,
}

impl VoiceTap {
    pub fn validate(&self) -> Result<(), AudioError> {
        if usize::from(self.listener) >= MAX_LISTENERS {
            return Err(AudioError::InvalidParameter {
                name: "voice tap",
                reason: "listener must be a listener slot",
            });
        }
        if !self.path.gain.is_finite() || self.path.gain < 0.0 || !self.path.offset.is_finite() {
            return Err(AudioError::InvalidParameter {
                name: "voice tap",
                reason: "gain must be finite and nonnegative and offset must be finite",
            });
        }
        self.path.occlusion.validate()
    }
}

/// Two losses one after the other.
pub fn accumulate(a: AudioOcclusion, b: AudioOcclusion) -> AudioOcclusion {
    let series = |a: f32, b: f32| 1.0 - (1.0 - a) * (1.0 - b);
    AudioOcclusion {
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
}

pub trait VoicePathInternal: Sized {
    /// `listener` as this path has it hear the voice. Moving the listener
    /// opposite the offset puts the voice at the virtual position from its point
    /// of view, so selection, attenuation, and panning need no other change.
    fn listener(&self, listener: &AudioListener) -> AudioListener;
}

impl VoicePathInternal for VoicePath {
    /// `listener` as this path has it hear the voice. Moving the listener
    /// opposite the offset puts the voice at the virtual position from its point
    /// of view, so selection, attenuation, and panning need no other change.
    fn listener(&self, listener: &AudioListener) -> AudioListener {
        let mut listener = *listener;
        listener.volume *= self.gain;
        listener.position -= self.offset.to_script();
        listener
    }
}

pub trait VoicePathsInternal: Sized {
    /// The listeners this voice renders against: a stack copy with each routed
    /// listener changed, or `None` when the real set applies untouched.
    fn listeners(&self, listeners: &ListenerSet) -> Option<ListenerSet>;

    /// `base` with what each route adds. A route that adds nothing leaves its
    /// slot exactly as it was.
    fn occlusion(&self, base: &[Option<AudioOcclusion>; MAX_LISTENERS]) -> [Option<AudioOcclusion>; MAX_LISTENERS];
}

impl VoicePathsInternal for VoicePaths {
    /// The listeners this voice renders against: a stack copy with each routed
    /// listener changed, or `None` when the real set applies untouched.
    fn listeners(&self, listeners: &ListenerSet) -> Option<ListenerSet> {
        if self.0.iter().all(Option::is_none) {
            return None;
        }
        let mut routed = *listeners;
        for (index, path) in self.0.iter().enumerate() {
            let (Some(path), Some(listener)) = (path, listeners.get(index)) else {
                continue;
            };
            // A validated path keeps a valid listener valid.
            routed.set(index, Some(path.listener(listener))).ok();
        }
        Some(routed)
    }

    /// `base` with what each route adds. A route that adds nothing leaves its
    /// slot exactly as it was.
    fn occlusion(&self, base: &[Option<AudioOcclusion>; MAX_LISTENERS]) -> [Option<AudioOcclusion>; MAX_LISTENERS] {
        let mut combined = *base;
        for (slot, path) in combined.iter_mut().zip(&self.0) {
            let Some(path) = path.filter(|path| path.occlusion != AudioOcclusion::default()) else {
                continue;
            };
            *slot = Some(slot.map_or(path.occlusion, |value| accumulate(value, path.occlusion)));
        }
        combined
    }
}
