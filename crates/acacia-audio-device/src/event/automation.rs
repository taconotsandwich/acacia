use super::Instrument;
use acacia_audio_mixer::dsp::chain::MAX_EFFECTS;
pub use acacia_audio_mixer::event::automation::MASTER_BUS;
pub use acacia_audio_mixer::event::automation::{Automation, AutomationTarget};
pub(crate) trait AutomationTargetEventInternal {
    fn validate(
        &self,
        instrument: &Instrument,
        bus: &str,
        points: &[(f32, f32)],
    ) -> Result<(), AudioError>;
}
impl AutomationTargetEventInternal for AutomationTarget {
    fn validate(
        &self,
        instrument: &Instrument,
        bus: &str,
        points: &[(f32, f32)],
    ) -> Result<(), AudioError> {
        let invalid = |reason: &str| Err(AudioError::InvalidEvent(reason.into()));
        match self {
            Self::Volume | Self::PlaybackRate | Self::Transposition => Ok(()),
            Self::EffectParam { slot, .. } if usize::from(*slot) >= MAX_EFFECTS => {
                invalid(&format!(
                    "slot: a bus has effect slots 0 to {}; there is no slot {slot}",
                    MAX_EFFECTS - 1
                ))
            }
            Self::EffectParam { .. } => Ok(()),
            Self::SendLevel { target_bus } => {
                if target_bus == bus {
                    invalid(&format!("target_bus: bus '{bus}' cannot send to itself"))
                } else if bus == MASTER_BUS {
                    invalid(&format!(
                        "target_bus: the {MASTER_BUS} bus has no sends, so this event cannot \
                         drive one"
                    ))
                } else if points.iter().any(|(_, level)| *level < 0.0) {
                    invalid("points: a send level cannot be negative")
                } else {
                    Ok(())
                }
            }
            Self::LayerVolume { layer } | Self::LayerPlaybackRate { layer } => {
                let count = match instrument {
                    Instrument::Layered { layers } => layers.len(),
                    Instrument::Command { .. }
                    | Instrument::Snapshot { .. }
                    | Instrument::Nested { .. }
                    | Instrument::Single { .. }
                    | Instrument::Multi { .. }
                    | Instrument::Scatterer { .. }
                    | Instrument::Programmer { .. }
                    | Instrument::Switch(_)
                    | Instrument::Playlist(_)
                    | Instrument::MusicSwitch(_)
                    | Instrument::Dialogue(_) => 0,
                };
                if usize::from(*layer) >= count {
                    return invalid("layer: the instrument has no such layer");
                }
                Ok(())
            }
            Self::BusVolume { .. } | Self::BusSendLevel { .. } | Self::BusEffectParam { .. } => {
                invalid(
                    "bus: bus state is shared by every instance, so bus targets belong in the \
                     project bus binding table, not on an event",
                )
            }
        }
    }
}
#[cfg(test)]
#[path = "../tests/event/automation/mod.rs"]
pub(crate) mod tests;

use acacia_audio_core::error::AudioError;
