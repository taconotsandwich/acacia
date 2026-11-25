use serde::{Deserialize, Serialize};

use super::{
    DialogueEvent, LayerCrossfade, MusicPlaylist, MusicSwitchContainer, SequenceMode,
    SequenceSettings, SwitchContainer,
};
use acacia_audio_core::error::AudioError;
use acacia_audio_mixer::{
    event::parameter::BuiltinParameter, event::parameter::ParameterDefinition,
};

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
    /// Empty when `event` supplies the layer instead.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub clip: String,
    #[serde(default = "unity")]
    pub volume: f32,
    #[serde(default = "unity")]
    pub playback_rate: f32,
    /// An event played as this layer, in place of a clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// The parameter range over which this layer sounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crossfade: Option<LayerCrossfade>,
}

impl Default for EventLayer {
    fn default() -> Self {
        Self {
            clip: String::new(),
            volume: 1.0,
            playback_rate: 1.0,
            event: None,
            crossfade: None,
        }
    }
}

impl EventLayer {
    test_access! {
        pub(super) fn validate(&self) -> Result<(), AudioError> {
            match &self.event {
                Some(_) if !self.clip.is_empty() => {
                    return Err(AudioError::InvalidEvent(
                        "event: a layer plays either a clip or an event".into(),
                    ));
                }
                Some(event) => non_empty("event", event)?,
                None => non_empty("clip", &self.clip)?,
            }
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
            if let Some(crossfade) = &self.crossfade {
                acacia_audio_core::validation::nested_field("crossfade", crossfade.validate())?;
            }
            Ok(())
        }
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
    /// A layer naming an event starts as a child on the same sample, without
    /// waiting for priming, and rules out seeking and authored transitions.
    Layered {
        layers: Vec<EventLayer>,
    },
    Single {
        clip: String,
    },
    /// Selects one entry per start. Clips come before events in selection order.
    Multi {
        clips: Vec<String>,
        selection: SelectionMode,
        /// Event assets selectable alongside the clips.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        events: Vec<String>,
        /// Playback of a sequential selection, which otherwise steps per start.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sequence: Option<SequenceSettings>,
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
    Switch(SwitchContainer),
    Playlist(MusicPlaylist),
    MusicSwitch(MusicSwitchContainer),
    Dialogue(DialogueEvent),
}

impl Instrument {
    /// Whether events of this instrument produce audio, directly or through a child.
    pub(super) fn has_audio(&self) -> bool {
        match self {
            Self::Nested { .. }
            | Self::Layered { .. }
            | Self::Single { .. }
            | Self::Multi { .. }
            | Self::Scatterer { .. }
            | Self::Programmer { .. }
            | Self::Switch(_)
            | Self::Playlist(_)
            | Self::MusicSwitch(_)
            | Self::Dialogue(_) => true,
            Self::Command { .. } | Self::Snapshot { .. } => false,
        }
    }

    /// Whether one start plays through a whole list of entries.
    pub(super) fn is_continuous_sequence(&self) -> bool {
        matches!(
            self,
            Self::Multi {
                sequence: Some(SequenceSettings {
                    mode: SequenceMode::Continuous,
                    ..
                }),
                ..
            }
        )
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
                if layers.is_empty()
                    || layers.len() > acacia_audio_voice::voice::group::MAX_GROUP_VOICES
                {
                    return Err(AudioError::InvalidEvent(
                        "layers: must contain one to sixteen clips".into(),
                    ));
                }
                for (index, layer) in layers.iter().enumerate() {
                    acacia_audio_core::validation::nested_field(
                        &format!("layers[{index}]"),
                        layer.validate(),
                    )?;
                }
                Ok(())
            }
            Self::Single { clip } => non_empty("clip", clip),
            Self::Multi {
                clips,
                selection,
                events,
                sequence,
            } => {
                if events.is_empty() {
                    validate_clips(clips)?;
                } else {
                    validate_entries("clips", clips)?;
                    validate_entries("events", events)?;
                }
                if let Some(sequence) = sequence {
                    if *selection != SelectionMode::Sequential {
                        return Err(AudioError::InvalidEvent(
                            "sequence: requires sequential selection".into(),
                        ));
                    }
                    acacia_audio_core::validation::nested_field("sequence", sequence.validate())?;
                }
                Ok(())
            }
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
            Self::Switch(switch) => switch.validate(),
            Self::Playlist(playlist) => playlist.validate(),
            Self::MusicSwitch(music_switch) => music_switch.validate(),
            Self::Dialogue(dialogue) => dialogue.validate(),
        }
    }

    /// Check what this instrument reads from the event's parameters.
    pub(super) fn validate_parameter_references(
        &self,
        parameters: &[ParameterDefinition],
    ) -> Result<(), AudioError> {
        match self {
            Self::Layered { layers } => {
                for (index, layer) in layers.iter().enumerate() {
                    let Some(crossfade) = &layer.crossfade else {
                        continue;
                    };
                    let name = crossfade.parameter.as_str();
                    if !parameters.iter().any(|parameter| parameter.name == name)
                        && BuiltinParameter::from_name(name).is_err()
                    {
                        return Err(AudioError::InvalidEvent(format!(
                            "layers[{index}].crossfade.parameter: unknown parameter '{name}'"
                        )));
                    }
                }
                Ok(())
            }
            Self::Switch(switch) => switch.validate_parameters(parameters),
            Self::MusicSwitch(music_switch) => music_switch.validate_parameters(parameters),
            Self::Dialogue(dialogue) => dialogue.validate_parameters(parameters),
            Self::Command { .. }
            | Self::Snapshot { .. }
            | Self::Nested { .. }
            | Self::Single { .. }
            | Self::Multi { .. }
            | Self::Scatterer { .. }
            | Self::Programmer { .. }
            | Self::Playlist(_) => Ok(()),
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
    validate_entries("clips", clips)
}

fn validate_entries(field: &str, entries: &[String]) -> Result<(), AudioError> {
    if let Some(index) = entries.iter().position(String::is_empty) {
        return Err(AudioError::InvalidEvent(format!(
            "{field}[{index}]: must not be empty"
        )));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/event/instrument/mod.rs"]
pub(crate) mod tests;

pub trait InstrumentInternal: Sized {
    /// Whether the event plays a clip timeline of its own to transition within.
    fn has_clip_timeline(&self) -> bool;

    /// Whether the event timeline can jump to a requested position.
    fn has_seekable_timeline(&self) -> bool;

    /// Whether events of this instrument start voices of their own, which carry
    /// presets and a timeline. The others act through a child or the mixer.
    fn owns_voices(&self) -> bool;

    /// Whether the timeline follows output time, because several voices keep
    /// independent pitched playheads, instead of one voice's playhead.
    fn timeline_follows_output(&self) -> bool;
}

impl InstrumentInternal for Instrument {
    /// Whether the event plays a clip timeline of its own to transition within.
    fn has_clip_timeline(&self) -> bool {
        match self {
            Self::Layered { layers } => layers.iter().all(|layer| layer.event.is_none()),
            Self::Multi { events, .. } => events.is_empty() && !self.is_continuous_sequence(),
            Self::Single { .. } | Self::Programmer { .. } => true,
            Self::Command { .. }
            | Self::Snapshot { .. }
            | Self::Nested { .. }
            | Self::Scatterer { .. }
            | Self::Switch(_)
            | Self::Playlist(_)
            | Self::MusicSwitch(_)
            | Self::Dialogue(_) => false,
        }
    }

    /// Whether the event timeline can jump to a requested position.
    fn has_seekable_timeline(&self) -> bool {
        match self {
            // A jump moves voices. It cannot reach into a layer's child.
            Self::Layered { layers } => layers.iter().all(|layer| layer.event.is_none()),
            // Where each entry starts follows from the lengths before it.
            Self::Multi { .. } => !self.is_continuous_sequence(),
            Self::Nested { .. }
            | Self::Single { .. }
            | Self::Programmer { .. }
            | Self::Switch(_)
            | Self::Playlist(_)
            | Self::MusicSwitch(_)
            | Self::Dialogue(_) => true,
            Self::Command { .. } | Self::Snapshot { .. } | Self::Scatterer { .. } => false,
        }
    }

    /// Whether events of this instrument start voices of their own, which carry
    /// presets and a timeline. The others act through a child or the mixer.
    fn owns_voices(&self) -> bool {
        match self {
            Self::Layered { .. }
            | Self::Single { .. }
            | Self::Multi { .. }
            | Self::Scatterer { .. }
            | Self::Programmer { .. } => true,
            Self::Command { .. }
            | Self::Snapshot { .. }
            | Self::Nested { .. }
            | Self::Switch(_)
            | Self::Playlist(_)
            | Self::MusicSwitch(_)
            | Self::Dialogue(_) => false,
        }
    }

    /// Whether the timeline follows output time, because several voices keep
    /// independent pitched playheads, instead of one voice's playhead.
    fn timeline_follows_output(&self) -> bool {
        match self {
            Self::Layered { .. } | Self::Scatterer { .. } => true,
            Self::Multi { .. } => self.is_continuous_sequence(),
            Self::Command { .. }
            | Self::Snapshot { .. }
            | Self::Nested { .. }
            | Self::Single { .. }
            | Self::Programmer { .. }
            | Self::Switch(_)
            | Self::Playlist(_)
            | Self::MusicSwitch(_)
            | Self::Dialogue(_) => false,
        }
    }
}
