use std::f32::consts::PI;

use acacia_audio_core::engine::{AssetReferences, Validate};
use serde::{Deserialize, Serialize};

use super::{require, require_non_negative, require_text, require_unit_range};
use acacia_audio_core::AudioError;
use acacia_audio_effects::{CurveShape, CurveShapeInternal as _};

const MAX_DIFFRACTION_POINTS: usize = 64;

fn unity() -> f32 {
    1.0
}

fn require_reference(field: &'static str, value: Option<&String>) -> Result<(), AudioError> {
    value.map_or(Ok(()), |value| require_text(field, value))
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
    name: String,
    /// An event looped while the listener is in the room.
    #[serde(default)]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "RoomTone", group = crate::spatial::rooms::descriptors::OptionalName)
    )]
    room_tone: Option<String>,
    #[serde(default = "unity")]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "RoomToneVolume", default = 1.0)
    )]
    room_tone_volume: f32,
    /// An `AudioSurfaceMaterialDefinition` asset for the room's walls.
    #[serde(default)]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "WallMaterial", group = crate::spatial::rooms::descriptors::OptionalName)
    )]
    wall_material: Option<String>,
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
    /// The name portals refer to the room by.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_name(&mut self, name: impl Into<String>) -> Result<(), AudioError> {
        let name = name.into();
        require_text("name", &name)?;
        self.name = name;
        Ok(())
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Result<Self, AudioError> {
        self.set_name(name)?;
        Ok(self)
    }

    /// An event looped while the listener is in the room.
    pub fn room_tone(&self) -> Option<&str> {
        self.room_tone.as_deref()
    }

    pub fn set_room_tone(&mut self, room_tone: Option<String>) -> Result<(), AudioError> {
        require_reference("room_tone", room_tone.as_ref())?;
        self.room_tone = room_tone;
        Ok(())
    }

    pub fn with_room_tone(mut self, room_tone: Option<String>) -> Result<Self, AudioError> {
        self.set_room_tone(room_tone)?;
        Ok(self)
    }

    /// Linear volume of the room tone.
    pub fn room_tone_volume(&self) -> f32 {
        self.room_tone_volume
    }

    /// Set the room tone volume, finite and not negative.
    pub fn set_room_tone_volume(&mut self, room_tone_volume: f32) -> Result<(), AudioError> {
        require_non_negative("room_tone_volume", room_tone_volume)?;
        self.room_tone_volume = room_tone_volume;
        Ok(())
    }

    pub fn with_room_tone_volume(mut self, room_tone_volume: f32) -> Result<Self, AudioError> {
        self.set_room_tone_volume(room_tone_volume)?;
        Ok(self)
    }

    /// An `AudioSurfaceMaterialDefinition` asset for the room's walls.
    pub fn wall_material(&self) -> Option<&str> {
        self.wall_material.as_deref()
    }

    pub fn set_wall_material(&mut self, wall_material: Option<String>) -> Result<(), AudioError> {
        require_reference("wall_material", wall_material.as_ref())?;
        self.wall_material = wall_material;
        Ok(())
    }

    pub fn with_wall_material(mut self, wall_material: Option<String>) -> Result<Self, AudioError> {
        self.set_wall_material(wall_material)?;
        Ok(self)
    }

    /// Whether the room could be heard as it stands.
    pub fn validate(&self) -> Result<(), AudioError> {
        require_text("name", &self.name)?;
        require_reference("room_tone", self.room_tone.as_ref())?;
        require_reference("wall_material", self.wall_material.as_ref())?;
        require_non_negative("room_tone_volume", self.room_tone_volume)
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
    name: String,
    #[serde(default)]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "FrontRoom", group = crate::spatial::rooms::descriptors::OptionalName)
    )]
    front_room: Option<String>,
    #[serde(default)]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "BackRoom", group = crate::spatial::rooms::descriptors::OptionalName)
    )]
    back_room: Option<String>,
    /// From 0 for fully closed to 1 for fully open.
    #[serde(default = "unity")]
    #[cfg_attr(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        node_component(rename = "Openness", default = 1.0)
    )]
    openness: f32,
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
    /// The name the portal is inspected by.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_name(&mut self, name: impl Into<String>) -> Result<(), AudioError> {
        let name = name.into();
        require_text("name", &name)?;
        self.name = name;
        Ok(())
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Result<Self, AudioError> {
        self.set_name(name)?;
        Ok(self)
    }

    /// The room on the front side, `None` for outdoors.
    pub fn front_room(&self) -> Option<&str> {
        self.front_room.as_deref()
    }

    pub fn set_front_room(&mut self, front_room: Option<String>) -> Result<(), AudioError> {
        require_reference("front_room", front_room.as_ref())?;
        self.front_room = front_room;
        Ok(())
    }

    pub fn with_front_room(mut self, front_room: Option<String>) -> Result<Self, AudioError> {
        self.set_front_room(front_room)?;
        Ok(self)
    }

    /// The room on the back side, `None` for outdoors.
    pub fn back_room(&self) -> Option<&str> {
        self.back_room.as_deref()
    }

    pub fn set_back_room(&mut self, back_room: Option<String>) -> Result<(), AudioError> {
        require_reference("back_room", back_room.as_ref())?;
        self.back_room = back_room;
        Ok(())
    }

    pub fn with_back_room(mut self, back_room: Option<String>) -> Result<Self, AudioError> {
        self.set_back_room(back_room)?;
        Ok(self)
    }

    /// From 0 for fully closed to 1 for fully open.
    pub fn openness(&self) -> f32 {
        self.openness
    }

    /// Set how open the portal is, from 0 to 1.
    pub fn set_openness(&mut self, openness: f32) -> Result<(), AudioError> {
        require_unit_range("openness", openness)?;
        self.openness = openness;
        Ok(())
    }

    pub fn with_openness(mut self, openness: f32) -> Result<Self, AudioError> {
        self.set_openness(openness)?;
        Ok(self)
    }

    /// Whether the portal connects two sides as it stands.
    pub fn validate(&self) -> Result<(), AudioError> {
        require_text("name", &self.name)?;
        require_reference("front_room", self.front_room.as_ref())?;
        require_reference("back_room", self.back_room.as_ref())?;
        require(
            self.front_room.is_some() || self.back_room.is_some(),
            "front_room",
            "a portal needs a room on one side",
        )?;
        require(
            self.front_room != self.back_room,
            "back_room",
            "must differ from front_room",
        )?;
        require_unit_range("openness", self.openness)
    }
}

/// How the angle around a portal's edge becomes obstruction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioDiffractionSettings {
    /// The longest chain of portals sound follows. Zero turns diffraction off.
    pub max_portals: u8,
    /// Ascending `(angle, obstruction)` points, with the angle in radians from
    /// 0 to pi and obstruction from 0 to 1.
    pub points: Vec<(f32, f32)>,
    pub shape: CurveShape,
}

impl AudioDiffractionSettings {
    /// Replaces [`Self::max_portals`].
    pub fn with_max_portals(mut self, max_portals: u8) -> Self {
        self.max_portals = max_portals;
        self
    }

    /// Replaces [`Self::points`].
    pub fn with_points(mut self, points: Vec<(f32, f32)>) -> Self {
        self.points = points;
        self
    }

    /// Replaces [`Self::shape`].
    pub fn with_shape(mut self, shape: CurveShape) -> Self {
        self.shape = shape;
        self
    }
}

impl Default for AudioDiffractionSettings {
    fn default() -> Self {
        Self {
            max_portals: 4,
            points: vec![(0.0, 0.0), (PI, 1.0)],
            shape: CurveShape::Linear,
        }
    }
}

/// What the engine evaluates of [`AudioDiffractionSettings`].
pub trait DiffractionInternal {
    /// The obstruction a route turning by `angle` radians picks up. `shape` bends the
    /// way between two points, and the ends hold beyond the range.
    fn obstruction(&self, angle: f32) -> f32;
}

impl DiffractionInternal for AudioDiffractionSettings {
    fn obstruction(&self, angle: f32) -> f32 {
        let Some(above) = self.points.iter().position(|(at, _)| *at >= angle) else {
            return self.points.last().map_or(0.0, |(_, value)| *value);
        };
        let (high_at, high) = self.points[above];
        if above == 0 {
            return high;
        }
        let (low_at, low) = self.points[above - 1];
        let progress = f64::from((angle - low_at) / (high_at - low_at));
        low + (high - low) * self.shape.sample(progress) as f32
    }
}

impl Validate for AudioDiffractionSettings {
    fn validate(&self) -> Result<(), AudioError> {
        require(
            (1..=MAX_DIFFRACTION_POINTS).contains(&self.points.len()),
            "points",
            "must hold one to 64 points",
        )?;
        for (index, (angle, obstruction)) in self.points.iter().enumerate() {
            require(
                (0.0..=PI).contains(angle),
                "points",
                "each angle must be between 0 and pi radians",
            )?;
            require_unit_range("points", *obstruction)?;
            require(
                index == 0 || self.points[index - 1].0 < *angle,
                "points",
                "each angle must be above the previous point's",
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/schema/room.rs"]
mod tests;
