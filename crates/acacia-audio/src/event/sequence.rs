use serde::{Deserialize, Serialize};

use crate::{AudioError, Fade};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SequenceMode {
    /// Each start plays the next entry and finishes with it.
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
    /// Passes through the list. Zero loops until stopped.
    pub loop_count: u32,
    pub item_crossfade: Fade,
}

impl Default for SequenceSettings {
    fn default() -> Self {
        Self {
            mode: SequenceMode::Step,
            loop_count: 1,
            item_crossfade: Fade::NONE,
        }
    }
}

impl SequenceSettings {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        super::nested_field("item_crossfade", self.item_crossfade.validate())
    }
}
