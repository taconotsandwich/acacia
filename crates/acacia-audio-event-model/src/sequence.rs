use acacia_audio_core::engine::Validate;
use serde::{Deserialize, Serialize};

use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioError;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SequenceMode {
    /// Each start plays the next entry and finishes with it. The list wraps at
    /// its end.
    #[default]
    Step,
    /// One start plays through the entries in order.
    Continuous,
}

/// Playback of a sequential [`Instrument::Multi`](super::Instrument::Multi).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SequenceSettings {
    pub mode: SequenceMode,
    /// Passes through the list in one continuous start. Zero loops until stopped.
    pub loop_count: u32,
    /// How one clip of a continuous start hands over to the next entry. It lasts
    /// at most half of the outgoing clip.
    pub item_crossfade: AudioFade,
}

impl Default for SequenceSettings {
    fn default() -> Self {
        Self {
            mode: SequenceMode::Step,
            loop_count: 1,
            item_crossfade: AudioFade::IMMEDIATE,
        }
    }
}

impl SequenceSettings {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        acacia_audio_core::validation::nested_field("item_crossfade", self.item_crossfade.validate())
    }
}
