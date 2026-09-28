use serde::{Deserialize, Serialize};

use crate::error::AudioError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionMode {
    Random,
    Sequential,
    Shuffle,
    RandomNoRepeat,
}

/// One clip in a synchronized layered instrument. Volume and playback rate multiply
/// the event controls. All layers start on the same DSP sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventLayer {
    pub clip: String,
    #[serde(default = "unity")]
    pub volume: f32,
    #[serde(default = "unity")]
    pub playback_rate: f32,
}

fn unity() -> f32 {
    1.0
}

/// What an event plays. Clip references are asset paths that instances
/// resolve when they start; the definition never holds clip data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Instrument {
    /// Execute one action and finish. Start actions pass quantization to the
    /// launched event; control actions execute on the first update at or after
    /// the requested DSP boundary. Pause defers execution.
    Command {
        command: super::EventCommand,
    },
    /// Hold a shared snapshot until stopped, keyed off, or the optional duration
    /// elapses. Each event owns a claim; only the last release fades the mix out.
    /// Concurrent claims share the first activation's timing. Pause freezes the
    /// event duration; the shared mix continues to follow the DSP clock.
    Snapshot {
        snapshot: String,
        #[serde(default)]
        duration_seconds: Option<f32>,
    },
    /// Own one instance of another event asset. The child keeps its own effects
    /// and timeline; parent gain, playback rate, pause and placement are inherited.
    Nested {
        event: String,
        #[serde(default)]
        parameters: std::collections::BTreeMap<String, f32>,
        /// Follow matching local parent parameters on each update. Explicit
        /// overrides above take precedence. Child base values remain independent.
        #[serde(default)]
        inherit_parameters: bool,
        /// Route the child through the parent's effective bus. Otherwise the
        /// child uses its own authored bus. Selected when the child starts.
        #[serde(default)]
        inherit_bus: bool,
    },
    /// Up to sixteen clips, loaded and submitted together. The event timeline
    /// measures output time; each layer keeps its own pitched clip playhead.
    /// All layers wait for stream priming. The timeline begins at their actual
    /// output start; rejecting a member before that start cancels the group.
    /// Seeking restarts each clip at the requested output time multiplied by
    /// its current effective playback rate, including layers that already finished.
    Layered {
        layers: Vec<EventLayer>,
    },
    Single {
        clip: String,
    },
    Multi {
        clips: Vec<String>,
        selection: SelectionMode,
    },
    Scatterer {
        clips: Vec<String>,
        interval_seconds: (f32, f32),
        spread: f32,
        count: u32,
    },
    Programmer {
        name: String,
    },
}

impl Instrument {
    pub fn validate(&self) -> Result<(), AudioError> {
        match self {
            Self::Command { command } => command.validate(),
            Self::Snapshot {
                snapshot,
                duration_seconds,
            } => {
                non_empty("snapshot", snapshot)?;
                if duration_seconds.is_some_and(|seconds| !seconds.is_finite() || seconds <= 0.0) {
                    return Err(AudioError::InvalidEvent(
                        "snapshot duration must be finite and positive".into(),
                    ));
                }
                Ok(())
            }
            Self::Nested {
                event, parameters, ..
            } => {
                non_empty("event", event)?;
                super::reference::validate_overrides(parameters)
            }
            Self::Layered { layers } => {
                if layers.is_empty() || layers.len() > crate::command::MAX_GROUP_VOICES {
                    return Err(AudioError::InvalidEvent(
                        "layers: must contain one to sixteen clips".into(),
                    ));
                }
                for (index, layer) in layers.iter().enumerate() {
                    non_empty(&format!("layers[{index}].clip"), &layer.clip)?;
                    if !layer.volume.is_finite() || layer.volume < 0.0 {
                        return Err(AudioError::InvalidEvent(format!(
                            "layers[{index}].volume: must be finite and non-negative"
                        )));
                    }
                    if !layer.playback_rate.is_finite()
                        || !(1.0 / 16.0..=4.0).contains(&layer.playback_rate)
                    {
                        return Err(AudioError::InvalidEvent(format!(
                            "layers[{index}].playback_rate: must be between 1/16 and 4"
                        )));
                    }
                }
                Ok(())
            }
            Self::Single { clip } => non_empty("clip", clip),
            Self::Multi { clips, .. } => validate_clips(clips),
            Self::Scatterer {
                clips,
                interval_seconds: (min, max),
                spread,
                count,
            } => {
                validate_clips(clips)?;
                if !(min.is_finite() && *min >= 0.0) {
                    return Err(AudioError::InvalidEvent(format!(
                        "interval_seconds.0: {min} must be finite and non-negative"
                    )));
                }
                if !(max.is_finite() && max >= min) {
                    return Err(AudioError::InvalidEvent(format!(
                        "interval_seconds.1: {max} must be at least the minimum {min}"
                    )));
                }
                if !(spread.is_finite() && *spread >= 0.0) {
                    return Err(AudioError::InvalidEvent(format!(
                        "spread: {spread} must be finite and non-negative"
                    )));
                }
                if *count == 0 {
                    return Err(AudioError::InvalidEvent(
                        "count: must be at least 1".to_string(),
                    ));
                }
                Ok(())
            }
            Self::Programmer { name } => non_empty("name", name),
        }
    }
}

fn non_empty(field: &str, value: &str) -> Result<(), AudioError> {
    if value.is_empty() {
        return Err(AudioError::InvalidEvent(format!(
            "{field}: must not be empty"
        )));
    }
    Ok(())
}

fn validate_clips(clips: &[String]) -> Result<(), AudioError> {
    if clips.is_empty() {
        return Err(AudioError::InvalidEvent(
            "clips: must reference at least one clip".to_string(),
        ));
    }
    if let Some(index) = clips.iter().position(String::is_empty) {
        return Err(AudioError::InvalidEvent(format!(
            "clips[{index}]: must not be empty"
        )));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/event/instrument/mod.rs"]
mod tests;
