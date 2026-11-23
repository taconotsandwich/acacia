use serde::{Deserialize, Serialize};

use acacia_audio_core::AudioError;

/// The musical boundary a stinger or music transition waits for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MusicSync {
    #[default]
    Immediate,
    NextBeat,
    NextBar,
    /// The next timeline marker with this name in the playing segment.
    NextCue {
        name: String,
    },
    /// The playing segment's exit cue.
    ExitCue,
}

impl MusicSync {
    test_access! {
        pub(super) fn validate(&self) -> Result<(), AudioError> {
            match self {
                Self::NextCue { name } if name.is_empty() => Err(AudioError::InvalidEvent(
                    "sync.name: must not be empty".into(),
                )),
                Self::Immediate
                | Self::NextBeat
                | Self::NextBar
                | Self::NextCue { .. }
                | Self::ExitCue => Ok(()),
            }
        }
    }
}

/// An event layered over the music when a named trigger fires.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stinger {
    pub trigger: String,
    pub event: String,
    #[serde(default)]
    pub sync: MusicSync,
    /// Ignore the trigger for this long after the stinger last played.
    #[serde(default)]
    pub dont_repeat_seconds: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StingerTable {
    pub entries: Vec<Stinger>,
}

impl StingerTable {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn references(&self) -> Vec<&str> {
        self.entries
            .iter()
            .map(|stinger| stinger.event.as_str())
            .collect()
    }

    pub(super) fn references_mut(&mut self) -> Vec<&mut String> {
        self.entries
            .iter_mut()
            .map(|stinger| &mut stinger.event)
            .collect()
    }
    test_access! {

        pub(super) fn validate(&self) -> Result<(), AudioError> {
            for (index, stinger) in self.entries.iter().enumerate() {
                let invalid = |reason: &str| {
                    Err(AudioError::InvalidEvent(format!(
                        "entries[{index}].{reason}"
                    )))
                };
                if stinger.trigger.is_empty() {
                    return invalid("trigger: must not be empty");
                }
                if self.entries[..index]
                    .iter()
                    .any(|other| other.trigger == stinger.trigger)
                {
                    return invalid("trigger: must be unique in the table");
                }
                if stinger.event.is_empty() {
                    return invalid("event: must not be empty");
                }
                if !(stinger.dont_repeat_seconds.is_finite() && stinger.dont_repeat_seconds >= 0.0) {
                    return invalid("dont_repeat_seconds: must be finite and non-negative");
                }
                acacia_audio_core::validation::nested_field(&format!("entries[{index}]"), stinger.sync.validate())?;
            }
            Ok(())
        }
    }
}
