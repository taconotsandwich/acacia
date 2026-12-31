use acacia_audio_core::engine::{AssetReferences, Validate};
use serde::{Deserialize, Serialize};

use super::{invalid, non_empty, unit_range};
use acacia_audio_core::AudioError;
use acacia_audio_effects::{CurveShape, CurveShapeInternal as _};

const MAX_DIFFRACTION_POINTS: usize = 64;

fn unity() -> f32 {
    1.0
}

fn non_empty_reference(field: &str, value: Option<&String>) -> Result<(), AudioError> {
    value.map_or(Ok(()), |value| non_empty(field, value))
}

/// A volume of space with its own tone and wall material. Geometry and priority
/// come from the co-located enabled `Zone2D` or `Zone3D` on the same node, and
/// reverb sends optionally come from that zone's `ZoneProfile` (`AudioReverbSend`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
#[cfg_attr(
    any(feature = "dimension-2d", feature = "dimension-3d"),
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioRoom",
        icon = acacia_node::EditorIcons::CUBE,
        category = Audio
    )
)]
#[component(enableable)]
pub struct AudioRoom {
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "Name", default = String::from("Room"))
    )]
    pub name: String,
    /// An event looped while the listener is in the room.
    #[serde(default)]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "RoomTone", group = crate::spatial::rooms::descriptors::OptionalName)
    )]
    pub room_tone: Option<String>,
    #[serde(default = "unity")]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "RoomToneVolume", default = 1.0)
    )]
    pub room_tone_volume: f32,
    /// An `AudioSurfaceMaterialDefinition` asset for the room's walls.
    #[serde(default)]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "WallMaterial", group = crate::spatial::rooms::descriptors::OptionalName)
    )]
    pub wall_material: Option<String>,
}

impl Default for AudioRoom {
    fn default() -> Self {
        Self {
            name: String::from("Room"),
            room_tone: None,
            room_tone_volume: 1.0,
            wall_material: None,
        }
    }
}

impl AudioRoom {
    pub fn validate(&self) -> Result<(), AudioError> {
        non_empty("name", &self.name)?;
        non_empty_reference("room_tone", self.room_tone.as_ref())?;
        non_empty_reference("wall_material", self.wall_material.as_ref())?;
        if !(self.room_tone_volume.is_finite() && self.room_tone_volume >= 0.0) {
            return Err(invalid("room_tone_volume: must be finite and non-negative"));
        }
        Ok(())
    }
}

impl AssetReferences for AudioRoom {
    fn asset_references(&self) -> impl Iterator<Item = &str> {
        self.room_tone
            .as_deref()
            .into_iter()
            .chain(self.wall_material.as_deref())
    }

    fn asset_references_mut(&mut self) -> Vec<&mut String> {
        self.room_tone
            .as_mut()
            .into_iter()
            .chain(self.wall_material.as_mut())
            .collect()
    }
}

/// An opening between two rooms, or between a room and outdoors when a side is
/// absent. Rooms are named as in [`AudioRoom::name`]. Opening bounds come from
/// the co-located enabled `Zone2D` (`Rect`/`Circle`) or `Zone3D` (`Box`/`Sphere`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
#[cfg_attr(
    any(feature = "dimension-2d", feature = "dimension-3d"),
    derive(acacia_node::NodeComponent),
    node_component(
        key = "acacia.audio.AudioPortal",
        icon = acacia_node::EditorIcons::ARROWS_POINTING_OUT,
        category = Audio
    )
)]
#[component(enableable)]
pub struct AudioPortal {
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "Name", default = String::from("Portal"))
    )]
    pub name: String,
    #[serde(default)]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "FrontRoom", group = crate::spatial::rooms::descriptors::OptionalName)
    )]
    pub front_room: Option<String>,
    #[serde(default)]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "BackRoom", group = crate::spatial::rooms::descriptors::OptionalName)
    )]
    pub back_room: Option<String>,
    /// From 0 for fully closed to 1 for fully open.
    #[serde(default = "unity")]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "Openness", default = 1.0)
    )]
    pub openness: f32,
}

impl Default for AudioPortal {
    fn default() -> Self {
        Self {
            name: String::from("Portal"),
            front_room: None,
            back_room: None,
            openness: 1.0,
        }
    }
}

impl AudioPortal {
    pub fn validate(&self) -> Result<(), AudioError> {
        non_empty("name", &self.name)?;
        non_empty_reference("front_room", self.front_room.as_ref())?;
        non_empty_reference("back_room", self.back_room.as_ref())?;
        if self.front_room.is_none() && self.back_room.is_none() {
            return Err(invalid("front_room: a portal needs a room on one side"));
        }
        if self.front_room == self.back_room {
            return Err(invalid("back_room: must differ from front_room"));
        }
        unit_range("openness", self.openness)
    }
}

/// How the angle around a portal's edge becomes obstruction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioDiffractionSettings {
    /// The longest chain of portals sound follows. Zero turns diffraction off.
    pub max_portals: u8,
    /// Ascending `(degrees, obstruction)` points, with degrees from 0 to 180
    /// and obstruction from 0 to 1.
    pub points: Vec<(f32, f32)>,
    pub shape: CurveShape,
}

impl Default for AudioDiffractionSettings {
    fn default() -> Self {
        Self {
            max_portals: 4,
            points: vec![(0.0, 0.0), (180.0, 1.0)],
            shape: CurveShape::Linear,
        }
    }
}

/// What the engine evaluates of [`AudioDiffractionSettings`].
pub trait DiffractionInternal {
    /// The obstruction a route turning by `degrees` picks up. `shape` bends the
    /// way between two points, and the ends hold beyond the range.
    fn obstruction(&self, degrees: f32) -> f32;
}

impl DiffractionInternal for AudioDiffractionSettings {
    fn obstruction(&self, degrees: f32) -> f32 {
        let Some(above) = self.points.iter().position(|(at, _)| *at >= degrees) else {
            return self.points.last().map_or(0.0, |(_, value)| *value);
        };
        let (high_at, high) = self.points[above];
        if above == 0 {
            return high;
        }
        let (low_at, low) = self.points[above - 1];
        let progress = f64::from((degrees - low_at) / (high_at - low_at));
        low + (high - low) * self.shape.sample(progress) as f32
    }
}

impl Validate for AudioDiffractionSettings {
    fn validate(&self) -> Result<(), AudioError> {
        if self.points.is_empty() || self.points.len() > MAX_DIFFRACTION_POINTS {
            return Err(invalid(format!(
                "points: must hold one to {MAX_DIFFRACTION_POINTS} points"
            )));
        }
        for (index, (degrees, obstruction)) in self.points.iter().enumerate() {
            if !(0.0..=180.0).contains(degrees) {
                return Err(invalid(format!(
                    "points[{index}].0: {degrees} must be between 0 and 180"
                )));
            }
            unit_range(&format!("points[{index}].1"), *obstruction)?;
            if index > 0 && self.points[index - 1].0 >= *degrees {
                return Err(invalid(format!(
                    "points[{index}].0: {degrees} must be above the previous point"
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/schema/room.rs"]
mod tests;
