//! The lens effects a 3D camera opts into. A renderer feature that draws an
//! effect draws it only for the cameras whose effects name it, so one
//! renderer serves cameras with and without it.

use std::ops::{BitOr, BitOrAssign};

use acacia_api_desc as desc;
use acacia_binary::Table;
use acacia_node::node_component::group_key;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeError};

/// A set of lens effects, stored as bit flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct CameraEffects(u8);

impl CameraEffects {
    /// No effect.
    pub const NONE: Self = Self(0);
    /// Blur what lies off the plane the camera's lens focuses on.
    pub const DEPTH_OF_FIELD: Self = Self(1);
    /// Blur along the motion of the camera and the objects it sees.
    pub const MOTION_BLUR: Self = Self(2);
    /// Every effect there is.
    pub const ALL: Self = Self(3);

    /// The flags as bits.
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// The effects `bits` names, or `None` when it sets a bit that names no
    /// effect.
    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits & !Self::ALL.0 == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    /// Whether every effect in `other` is in this set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Add the effects in `other` to this set when `on`, else take them out.
    pub fn set(&mut self, other: Self, on: bool) {
        if on {
            self.0 |= other.0;
        } else {
            self.0 &= !other.0;
        }
    }
}

impl BitOr for CameraEffects {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOrAssign for CameraEffects {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

/// Error decoding a [`CameraEffects`] bitmask that sets unknown bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidCameraEffectsError {
    UnknownBits(u8),
}

impl std::fmt::Display for InvalidCameraEffectsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownBits(bits) => write!(f, "camera effects {bits:#04x} name no effect"),
        }
    }
}

impl std::error::Error for InvalidCameraEffectsError {}

impl TryFrom<u8> for CameraEffects {
    type Error = InvalidCameraEffectsError;

    fn try_from(bits: u8) -> Result<Self, InvalidCameraEffectsError> {
        Self::from_bits(bits).ok_or(InvalidCameraEffectsError::UnknownBits(bits))
    }
}

impl From<CameraEffects> for u8 {
    fn from(effects: CameraEffects) -> u8 {
        effects.0
    }
}

/// The effects author as one switch each, named after the field.
impl DescriptorFieldGroup for CameraEffects {
    type Value = Self;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        [("DepthOfField", "Depth Of Field"), ("MotionBlur", "Motion Blur")]
            .into_iter()
            .map(|(suffix, _label)| {
                desc::field_descriptor!(
                    format!("{field}{suffix}"),
                    format!("{_display} {_label}"),
                    desc::FieldType::Bool
                )
            })
            .collect()
    }

    fn encode_group(value: &Self, field: &str, table: &mut Table) {
        for (suffix, flag) in [
            ("DepthOfField", Self::DEPTH_OF_FIELD),
            ("MotionBlur", Self::MOTION_BLUR),
        ] {
            table.insert(format!("{field}{suffix}"), value.contains(flag).encode_field());
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self, NodeError> {
        let mut effects = Self::NONE;
        for (suffix, flag) in [
            ("DepthOfField", Self::DEPTH_OF_FIELD),
            ("MotionBlur", Self::MOTION_BLUR),
        ] {
            effects.set(flag, group_key(component, &format!("{field}{suffix}"), table, false)?);
        }
        Ok(effects)
    }
}

#[cfg(test)]
#[path = "tests/camera_effects/mod.rs"]
mod tests;
