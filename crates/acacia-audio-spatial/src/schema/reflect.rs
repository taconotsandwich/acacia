use acacia_audio_core::engine::Validate;
use acacia_core::{Asset, Resource};
use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::{require, require_finite};
use acacia_audio_core::AudioError;

const MAX_EMITTER_POSITIONS: usize = 64;

/// Image-source early reflections from declared geometry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioReflectSettings {
    pub enabled: bool,
    /// Bounces followed from the source, from one to four.
    pub max_order: u8,
    pub max_reflections: u16,
    pub max_distance: f32,
    pub level_db: f32,
}

impl AudioReflectSettings {
    /// Replaces [`Self::enabled`].
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Replaces [`Self::max_order`].
    pub fn with_max_order(mut self, max_order: u8) -> Self {
        self.max_order = max_order;
        self
    }

    /// Replaces [`Self::max_reflections`].
    pub fn with_max_reflections(mut self, max_reflections: u16) -> Self {
        self.max_reflections = max_reflections;
        self
    }

    /// Replaces [`Self::max_distance`].
    pub fn with_max_distance(mut self, max_distance: f32) -> Self {
        self.max_distance = max_distance;
        self
    }

    /// Replaces [`Self::level_db`].
    pub fn with_level_db(mut self, level_db: f32) -> Self {
        self.level_db = level_db;
        self
    }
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

impl Validate for AudioReflectSettings {
    fn validate(&self) -> Result<(), AudioError> {
        require(
            (1..=4).contains(&self.max_order),
            "max_order",
            "must be between 1 and 4",
        )?;
        require(self.max_reflections > 0, "max_reflections", "must be at least 1")?;
        require(
            self.max_distance.is_finite() && self.max_distance > 0.0,
            "max_distance",
            "must be finite and positive",
        )?;
        require_finite("level_db", self.level_db)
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
    positions: Vec<Vec3>,
    #[serde(default)]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "Mode")
    )]
    mode: MultiPositionMode,
}

impl MultiPositionEmitter {
    /// An emitter heard from `positions`, one to 64 finite points local to the
    /// entity.
    pub fn new(positions: Vec<Vec3>, mode: MultiPositionMode) -> Result<Self, AudioError> {
        check_positions(&positions)?;
        Ok(Self { positions, mode })
    }

    pub fn positions(&self) -> &[Vec3] {
        &self.positions
    }

    pub fn set_positions(&mut self, positions: Vec<Vec3>) -> Result<(), AudioError> {
        check_positions(&positions)?;
        self.positions = positions;
        Ok(())
    }

    pub fn mode(&self) -> MultiPositionMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: MultiPositionMode) {
        self.mode = mode;
    }

    /// Whether the emitter could be heard as it stands. A component a scene
    /// adds starts without a position.
    pub fn validate(&self) -> Result<(), AudioError> {
        check_positions(&self.positions)
    }
}

fn check_positions(positions: &[Vec3]) -> Result<(), AudioError> {
    require(
        (1..=MAX_EMITTER_POSITIONS).contains(&positions.len()),
        "positions",
        "must hold one to 64 positions",
    )?;
    require(
        positions.iter().all(|point| point.is_finite()),
        "positions",
        "must all be finite",
    )
}
