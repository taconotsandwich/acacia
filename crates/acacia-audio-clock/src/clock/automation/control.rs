use crate::{AudioEffect, AudioEffectTargetKind, AudioSendTap, clock::automation::AutomationCurveInternal};

use super::AutomationCurve;
use acacia_audio_core::{AudioBusId, AudioError, AudioVoiceId};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ClockAutomationTarget {
    /// Multiplies the voice's base gain and volume fades before modulation.
    VoiceGain(AudioVoiceId),
    /// Overrides base pan in -1..=1 before modulation; cancellation reveals the current base pan.
    VoicePan(AudioVoiceId),
    /// Overrides independent transposition in -24..=24 semitones. The curve
    /// is evaluated on the output clock; the pitch processor retains its
    /// analysis window and bounded lookahead, like live transposition edits.
    VoiceTransposition(AudioVoiceId),
    /// Multiplies bus gain, fades, snapshots and VCA gain.
    BusGain(AudioBusId),
    /// Multiplies an existing voice send's base level before modulation.
    VoiceSend {
        voice: AudioVoiceId,
        bus: AudioBusId,
        tap: AudioSendTap,
    },
    /// Multiplies an existing bus send's base level at the source bus's DSP
    /// sample. Downstream latency delays the gain change together with audio.
    BusSend {
        source: AudioBusId,
        destination: AudioBusId,
        tap: AudioSendTap,
    },
    /// Overrides the current base or snapshot value; modulators combine
    /// afterward. Only float parameters with fixed latency qualify.
    EffectParameter { effect: AudioEffect, index: usize },
}

impl ClockAutomationTarget {
    fn range(self) -> Option<(f32, f32)> {
        match self {
            Self::VoiceGain(_) | Self::BusGain(_) | Self::VoiceSend { .. } | Self::BusSend { .. } => {
                Some((0.0, f32::MAX))
            }
            Self::VoicePan(_) => Some((-1.0, 1.0)),
            Self::VoiceTransposition(_) => Some((-24.0, 24.0)),
            Self::EffectParameter { .. } => None,
        }
    }
    pub fn validate_points(self, points: &[super::AutomationPoint]) -> Result<(), AudioError> {
        match self.range() {
            Some((min, max)) => AutomationCurve::validate_points_range(points, min, max),
            None => AutomationCurve::validate_points(points),
        }
    }
}

/// Identity of an accepted clock curve. Editing preserves identity; scheduling
/// another curve for the same target or cancelling it invalidates this handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AutomationHandle {
    pub(crate) id: u64,
    pub(crate) target: ClockAutomationTarget,
}

impl AutomationHandle {
    pub fn from_parts(id: u64, target: ClockAutomationTarget) -> Self {
        Self { id, target }
    }

    pub fn id(self) -> u64 {
        self.id
    }

    pub fn target(self) -> ClockAutomationTarget {
        self.target
    }
}

#[derive(Debug, Default, Clone)]
pub struct AutomationTrack {
    pub handle: Option<AutomationHandle>,
    pub curve: AutomationCurve,
}

impl AutomationTrack {
    pub fn get(&self, handle: AutomationHandle) -> Result<&AutomationCurve, AudioError> {
        if self.handle == Some(handle) {
            Ok(&self.curve)
        } else {
            Err(invalid("automation handle is stale"))
        }
    }
}
fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "automation",
        reason,
    }
}

pub trait AutomationHandleInternal: Sized {
    fn new(target: ClockAutomationTarget) -> Self;
}

impl AutomationHandleInternal for AutomationHandle {
    fn new(target: ClockAutomationTarget) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("audio automation identity space exhausted");
        Self { id, target }
    }
}
pub trait ClockAutomationTargetInternal: Sized + Copy {
    fn voice(self) -> Result<AudioVoiceId, AudioError>;

    fn voice_slot(self, send_slot: impl FnOnce(AudioBusId, AudioSendTap) -> Option<usize>)
    -> Result<usize, AudioError>;

    #[cfg(any(feature = "script-bridge", test, feature = "test-support"))]
    fn is_bus(self) -> bool;
}

impl ClockAutomationTargetInternal for ClockAutomationTarget {
    fn voice(self) -> Result<AudioVoiceId, AudioError> {
        match self {
            Self::VoiceGain(voice)
            | Self::VoicePan(voice)
            | Self::VoiceTransposition(voice)
            | Self::VoiceSend { voice, .. } => Ok(voice),
            Self::EffectParameter {
                effect:
                    AudioEffect {
                        target_kind: AudioEffectTargetKind::Voice(voice),
                        ..
                    },
                ..
            } => Ok(voice),
            _ => Err(invalid("use AudioMixer for bus automation")),
        }
    }

    fn voice_slot(
        self,
        send_slot: impl FnOnce(AudioBusId, AudioSendTap) -> Option<usize>,
    ) -> Result<usize, AudioError> {
        match self {
            Self::VoiceGain(_) => Ok(0),
            Self::VoicePan(_) => Ok(1),
            Self::VoiceSend { bus, tap, .. } => send_slot(bus, tap)
                .map(|slot| slot + 2)
                .ok_or_else(|| invalid("automation requires an existing send")),
            _ => Err(invalid("use AudioMixer for bus automation")),
        }
    }

    #[cfg(any(feature = "script-bridge", test, feature = "test-support"))]
    fn is_bus(self) -> bool {
        matches!(
            self,
            Self::BusGain(_)
                | Self::BusSend { .. }
                | Self::EffectParameter {
                    effect: AudioEffect {
                        target_kind: AudioEffectTargetKind::Bus(_),
                        ..
                    },
                    ..
                }
        )
    }
}

pub trait ClockAutomationValidationInternal: Sized {
    fn validate(self, curve: &AutomationCurve) -> Result<(), AudioError>;
}

impl ClockAutomationValidationInternal for ClockAutomationTarget {
    fn validate(self, curve: &AutomationCurve) -> Result<(), AudioError> {
        self.range().map_or(Ok(()), |(min, max)| curve.validate_range(min, max))
    }
}

#[cfg(test)]
#[path = "../../tests/clock/automation_control.rs"]
mod tests;
