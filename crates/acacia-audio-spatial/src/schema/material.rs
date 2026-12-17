use acacia_binary::Value;
use acacia_core::{Asset, Resource};
use serde::{Deserialize, Serialize};

use super::{invalid, non_empty, unit_range};
use crate::AudioOcclusion;
use acacia_audio_core::AudioError;
use acacia_audio_core::validation::nested_field;

/// How a surface treats sound passing through it and reflecting off it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioSurfaceMaterial {
    #[doc(hidden)]
    pub name: String,
    /// Loss through the surface when it blocks the direct path.
    #[serde(default)]
    #[doc(hidden)]
    pub transmission: AudioOcclusion,
    /// Energy absorbed per reflection in low, mid, and high bands, from 0 to 1.
    #[serde(default)]
    #[doc(hidden)]
    pub absorption: [f32; 3],
}

impl Resource for AudioSurfaceMaterial {}

impl Asset for AudioSurfaceMaterial {
    const TYPE_NAME: &'static str = "acacia.audio.audiosurfacematerial";
}

impl AudioSurfaceMaterial {
    /// Decode the binary value form and validate it.
    #[doc(hidden)]
    pub fn from_value(value: Value) -> Result<Self, AudioError> {
        let material: Self = acacia_binary::from_value(value).map_err(|error| invalid(error.to_string()))?;
        material.validate()?;
        Ok(material)
    }

    #[doc(hidden)]
    pub fn validate(&self) -> Result<(), AudioError> {
        non_empty("name", &self.name)?;
        nested_field("transmission", self.transmission.validate())?;
        for (index, absorption) in self.absorption.iter().enumerate() {
            unit_range(&format!("absorption[{index}]"), *absorption)?;
        }
        Ok(())
    }
}

/// What a collider's entity is made of, for geometry occlusion with
/// `surface_materials` on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
#[cfg_attr(
    any(feature = "dimension-2d", feature = "dimension-3d"),
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioSurface",
        icon = acacia_node::EditorIcons::SWATCH,
        category = Audio
    )
)]
#[component(enableable)]
pub struct AudioSurface {
    /// An `AudioSurfaceMaterial` asset. Empty counts as no material.
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "Material", default = String::new())
    )]
    pub material: String,
}
