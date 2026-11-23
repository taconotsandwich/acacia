use acacia_audio_mixer::VirtualSettingsInternal;
use serde::{Deserialize, Serialize};

use acacia_audio_core::error::AudioError;
use acacia_audio_core::validation::nested_field;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub name: String,
    pub position_seconds: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub name: String,
    pub start: f32,
    pub end: f32,
}

/// A command dispatched on the game-thread update after playback crosses its
/// position. Loops retrigger it; seeks skip intervening positions and rearm the
/// destination. Actions at the same position run in their definition order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineAction {
    pub position_seconds: f32,
    pub command: super::EventCommand,
}

impl Region {
    test_access! {
        fn validate(&self) -> Result<(), AudioError> {
            if !(self.start.is_finite() && self.start >= 0.0) {
                return Err(AudioError::InvalidEvent(format!(
                    "start: {} must be finite and non-negative",
                    self.start
                )));
            }
            if !(self.end.is_finite() && self.end > self.start) {
                return Err(AudioError::InvalidEvent(format!(
                    "end: {} must be after start {}",
                    self.end, self.start
                )));
            }
            Ok(())
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Timeline {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<TimelineAction>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<super::EventTransition>,
    pub markers: Vec<Marker>,
    pub regions: Vec<Region>,
    pub loop_region: Option<Region>,
    /// The musical grid of this event's clip, instead of the shared clock's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tempo: Option<super::TimelineTempo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cues: Option<super::SegmentCues>,
    #[serde(skip_serializing_if = "super::StingerTable::is_empty")]
    pub stingers: super::StingerTable,
    #[serde(
        skip_serializing_if = "acacia_audio_mixer::event::virtual_behavior::VirtualSettings::is_default"
    )]
    pub virtualization: acacia_audio_mixer::event::virtual_behavior::VirtualSettings,
}

impl Timeline {
    pub fn validate(&self) -> Result<(), AudioError> {
        if self.actions.len() > 256 || self.markers.len() + self.actions.len() > 4096 {
            return Err(AudioError::InvalidEvent(
                "at most 256 actions and 4096 combined markers/actions are supported".into(),
            ));
        }
        for (index, action) in self.actions.iter().enumerate() {
            if !action.position_seconds.is_finite() || action.position_seconds < 0.0 {
                return Err(AudioError::InvalidEvent(format!(
                    "actions[{index}].position_seconds must be finite and non-negative"
                )));
            }
            if index > 0 && self.actions[index - 1].position_seconds > action.position_seconds {
                return Err(AudioError::InvalidEvent(
                    "actions must be ordered by position".into(),
                ));
            }
            nested_field(
                &format!("actions[{index}].command"),
                action.command.validate(),
            )?;
        }
        for (index, marker) in self.markers.iter().enumerate() {
            if !(marker.position_seconds.is_finite() && marker.position_seconds >= 0.0) {
                return Err(AudioError::InvalidEvent(format!(
                    "markers[{index}].position_seconds: {} must be finite and non-negative",
                    marker.position_seconds
                )));
            }
        }
        for (index, region) in self.regions.iter().enumerate() {
            nested_field(&format!("regions[{index}]"), region.validate())?;
        }
        if let Some(region) = &self.loop_region {
            nested_field("loop_region", region.validate())?;
        }
        if let Some(tempo) = &self.tempo {
            nested_field("tempo", tempo.validate())?;
        }
        if let Some(cues) = &self.cues {
            nested_field("cues", cues.validate())?;
        }
        nested_field("stingers", self.stingers.validate())?;
        nested_field("virtualization", self.virtualization.validate())
    }
}

#[cfg(test)]
#[path = "../tests/event/timeline/mod.rs"]
pub(crate) mod tests;
