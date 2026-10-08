use super::AutomationCurve;
use crate::{AudioError, BusId, SendTap, VoiceId};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ClockAutomationTarget {
    /// Multiplies the voice's base gain and volume fades before modulation.
    VoiceGain(VoiceId),
    /// Overrides base pan in -1..=1 before modulation; cancellation reveals the current base pan.
    VoicePan(VoiceId),
    /// Overrides independent transposition in -24..=24 semitones. The curve
    /// is evaluated on the output clock; the pitch processor retains its
    /// analysis window and bounded lookahead, like live transposition edits.
    VoiceTransposition(VoiceId),
    /// Multiplies bus gain, fades, snapshots and VCA gain.
    BusGain(BusId),
    /// Multiplies an existing voice send's base level before modulation.
    VoiceSend {
        voice: VoiceId,
        bus: BusId,
        tap: SendTap,
    },
    /// Multiplies an existing bus send's base level at the source bus's DSP
    /// sample. Downstream latency delays the gain change together with audio.
    BusSend {
        source: BusId,
        destination: BusId,
        tap: SendTap,
    },
    /// Overrides the current base or snapshot value; modulators combine
    /// afterward. Only float parameters with fixed latency qualify.
    EffectParameter {
        effect: crate::EffectHandle,
        index: usize,
    },
}

impl ClockAutomationTarget {
    fn range(self) -> Option<(f32, f32)> {
        match self {
            Self::VoiceGain(_)
            | Self::BusGain(_)
            | Self::VoiceSend { .. }
            | Self::BusSend { .. } => Some((0.0, f32::MAX)),
            Self::VoicePan(_) => Some((-1.0, 1.0)),
            Self::VoiceTransposition(_) => Some((-24.0, 24.0)),
            Self::EffectParameter { .. } => None,
        }
    }

    pub(crate) fn validate(self, curve: &AutomationCurve) -> Result<(), AudioError> {
        self.range()
            .map_or(Ok(()), |(min, max)| curve.validate_range(min, max))
    }

    pub(crate) fn validate_points(
        self,
        points: &[super::AutomationPoint],
    ) -> Result<(), AudioError> {
        match self.range() {
            Some((min, max)) => AutomationCurve::validate_points_range(points, min, max),
            None => AutomationCurve::validate_points(points),
        }
    }

    pub(crate) fn voice(self) -> Result<VoiceId, AudioError> {
        match self {
            Self::VoiceGain(voice)
            | Self::VoicePan(voice)
            | Self::VoiceTransposition(voice)
            | Self::VoiceSend { voice, .. } => Ok(voice),
            Self::EffectParameter {
                effect:
                    crate::EffectHandle {
                        target: crate::EffectTarget::Voice(voice),
                        ..
                    },
                ..
            } => Ok(voice),
            _ => Err(invalid("use AudioMixer for bus automation")),
        }
    }

    #[cfg(any(feature = "ffi", test))]
    pub(crate) fn is_bus(self) -> bool {
        matches!(
            self,
            Self::BusGain(_)
                | Self::BusSend { .. }
                | Self::EffectParameter {
                    effect: crate::EffectHandle {
                        target: crate::EffectTarget::Bus(_),
                        ..
                    },
                    ..
                }
        )
    }

    pub(crate) fn voice_slot(
        self,
        sends: &[Option<crate::VoiceSend>],
    ) -> Result<usize, AudioError> {
        match self {
            Self::VoiceGain(_) => Ok(0),
            Self::VoicePan(_) => Ok(1),
            Self::VoiceSend { bus, tap, .. } => crate::voice::routing::send_slot(sends, bus, tap)
                .map(|slot| slot + 2)
                .ok_or_else(|| invalid("automation requires an existing send")),
            _ => Err(invalid("use AudioMixer for bus automation")),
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

#[derive(Debug, Default, Clone)]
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
