use acacia_binary::Value;
use acacia_core::{Asset, Resource};
use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::invalid;
use crate::AudioError;

const MAX_EMITTER_POSITIONS: usize = 64;

/// Image-source early reflections from declared geometry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioReflectSettings {
    pub enabled: bool,
    /// Bounces followed from the source, from one to four.
    pub max_order: u8,
    pub max_reflections: u16,
    pub max_distance: f32,
    pub level_db: f32,
}

impl Default for AudioReflectSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            max_order: 1,
            max_reflections: 16,
            max_distance: 100.0,
            level_db: 0.0,
        }
    }
}

impl Resource for AudioReflectSettings {}

impl Asset for AudioReflectSettings {
    const TYPE_NAME: &'static str = "acacia.audio.audioreflectsettings";
}

impl AudioReflectSettings {
    /// A project has one set of settings, in this document.
    pub const DOCUMENT_PATH: &'static str = "assets/audio/reflections.acaciadata";

    /// Decode the binary value form and validate it.
    pub fn from_value(value: Value) -> Result<Self, AudioError> {
        let settings: Self =
            acacia_binary::from_value(value).map_err(|error| invalid(error.to_string()))?;
        settings.validate()?;
        Ok(settings)
    }

    /// The runtime renders reflections off declared rooms.
    pub fn require_runtime_support() -> Result<(), AudioError> {
        Ok(())
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        if !(1..=4).contains(&self.max_order) {
            return Err(invalid("max_order: must be between 1 and 4"));
        }
        if self.max_reflections == 0 {
            return Err(invalid("max_reflections: must be at least 1"));
        }
        if !(self.max_distance.is_finite() && self.max_distance > 0.0) {
            return Err(invalid("max_distance: must be finite and positive"));
        }
        if !self.level_db.is_finite() {
            return Err(invalid("level_db: must be finite"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MultiPositionMode {
    /// One source at the position nearest the listener.
    #[default]
    SingleSource,
    /// One source per position, summed for the cost of one voice.
    MultiSource,
}

/// One voice heard from several places. A scene component on the entity playing
/// the voice, its positions local to that entity. Scale does not apply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
#[cfg_attr(
    any(feature = "dimension-2d", feature = "dimension-3d"),
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.MultiPositionEmitter",
        icon = acacia_node::EditorIcons::SPEAKER_WAVE,
        category = Audio
    )
)]
#[component(enableable)]
pub struct MultiPositionEmitter {
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(
            rename = "Positions",
            group = crate::spatial::rooms::descriptors::EmitterPositions
        )
    )]
    pub positions: Vec<Vec3>,
    #[serde(default)]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "Mode")
    )]
    pub mode: MultiPositionMode,
}

impl MultiPositionEmitter {
    /// The runtime renders every position on one voice.
    pub fn require_runtime_support() -> Result<(), AudioError> {
        Ok(())
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        if self.positions.is_empty() || self.positions.len() > MAX_EMITTER_POSITIONS {
            return Err(invalid(format!(
                "positions: must hold one to {MAX_EMITTER_POSITIONS} positions"
            )));
        }
        if let Some(index) = self.positions.iter().position(|point| !point.is_finite()) {
            return Err(invalid(format!("positions[{index}]: must be finite")));
        }
        Ok(())
    }
}
