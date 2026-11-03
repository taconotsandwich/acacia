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

impl EventLayer {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        non_empty("clip", &self.clip)?;
        if !self.volume.is_finite() || self.volume < 0.0 {
            return Err(AudioError::InvalidEvent(
                "volume: must be finite and non-negative".into(),
            ));
        }
        if !self.playback_rate.is_finite() || !(1.0 / 16.0..=4.0).contains(&self.playback_rate) {
            return Err(AudioError::InvalidEvent(
                "playback_rate: must be between 1/16 and 4".into(),
            ));
        }
        Ok(())
    }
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
    /// Hold an independent snapshot contribution until stopped, keyed off, or
    /// the optional duration elapses. Same-name contributions use their maximum
    /// current weight. Each event has its own fade and completion boundary.
    /// Pause freezes duration; fades continue to follow the DSP clock.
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
    /// Whether events of this instrument start voices of their own, which carry
    /// presets and a timeline. The others act through a child or the mixer.
    pub(super) fn owns_voices(&self) -> bool {
        match self {
            Self::Layered { .. }
            | Self::Single { .. }
            | Self::Multi { .. }
            | Self::Scatterer { .. }
            | Self::Programmer { .. } => true,
            Self::Command { .. } | Self::Snapshot { .. } | Self::Nested { .. } => false,
        }
    }

    /// Whether events of this instrument produce audio, directly or through a child.
    pub(super) fn has_audio(&self) -> bool {
        match self {
            Self::Nested { .. }
            | Self::Layered { .. }
            | Self::Single { .. }
            | Self::Multi { .. }
            | Self::Scatterer { .. }
            | Self::Programmer { .. } => true,
            Self::Command { .. } | Self::Snapshot { .. } => false,
        }
    }

    /// Whether the event timeline can jump to a requested position.
    pub(super) fn has_seekable_timeline(&self) -> bool {
        match self {
            Self::Nested { .. }
            | Self::Layered { .. }
            | Self::Single { .. }
            | Self::Multi { .. }
            | Self::Programmer { .. } => true,
            Self::Command { .. } | Self::Snapshot { .. } | Self::Scatterer { .. } => false,
        }
    }

    /// Whether the event plays a clip timeline of its own to transition within.
    pub(super) fn has_clip_timeline(&self) -> bool {
        match self {
            Self::Layered { .. }
            | Self::Single { .. }
            | Self::Multi { .. }
            | Self::Programmer { .. } => true,
            Self::Command { .. }
            | Self::Snapshot { .. }
            | Self::Nested { .. }
            | Self::Scatterer { .. } => false,
        }
    }

    /// Whether the timeline follows output time, because several voices keep
    /// independent pitched playheads, instead of one voice's playhead.
    pub(super) fn timeline_follows_output(&self) -> bool {
        match self {
            Self::Layered { .. } | Self::Scatterer { .. } => true,
            Self::Command { .. }
            | Self::Snapshot { .. }
            | Self::Nested { .. }
            | Self::Single { .. }
            | Self::Multi { .. }
            | Self::Programmer { .. } => false,
        }
    }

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
                    super::nested_field(&format!("layers[{index}]"), layer.validate())?;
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
