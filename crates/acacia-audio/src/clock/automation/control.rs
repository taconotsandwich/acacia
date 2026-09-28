use super::AutomationCurve;
use crate::{AudioError, BusId, VoiceId};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClockAutomationTarget {
    /// Multiplies the voice's base gain, fades and modulation.
    VoiceGain(VoiceId),
    /// Overrides base pan in -1..=1; cancellation reveals the current base pan.
    VoicePan(VoiceId),
    /// Multiplies bus gain, fades, snapshots and VCA gain.
    BusGain(BusId),
}

impl ClockAutomationTarget {
    pub(crate) fn validate(self, curve: &AutomationCurve) -> Result<(), AudioError> {
        match self {
            Self::VoiceGain(_) | Self::BusGain(_) => curve.validate_range(0.0, f32::MAX),
            Self::VoicePan(_) => curve.validate_range(-1.0, 1.0),
        }
    }

    pub(crate) fn voice_slot(self) -> Result<(VoiceId, usize), AudioError> {
        match self {
            Self::VoiceGain(voice) => Ok((voice, 0)),
            Self::VoicePan(voice) => Ok((voice, 1)),
            _ => Err(invalid("use AudioMixer for bus automation")),
        }
    }

    pub(crate) fn bus(self) -> Result<BusId, AudioError> {
        match self {
            Self::BusGain(bus) => Ok(bus),
            _ => Err(invalid("use AudioState for voice automation")),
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
    pub fn target(self) -> ClockAutomationTarget {
        self.target
    }

    pub(crate) fn new(target: ClockAutomationTarget) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("audio automation identity space exhausted");
        Self { id, target }
    }
}

#[derive(Debug, Default)]
pub(crate) struct AutomationTrack {
    pub(crate) handle: Option<AutomationHandle>,
    pub(crate) curve: AutomationCurve,
}

impl AutomationTrack {
    pub(crate) fn get(&self, handle: AutomationHandle) -> Result<&AutomationCurve, AudioError> {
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
