//! The cubemap sky a scene authors.

use std::fmt;

use acacia_core::AssetId;
use acacia_ecs::Component;
use serde::{Deserialize, Serialize};

/// A sky drawn from a cubemap: six face images and the luminance they stand
/// for.
///
/// Each face is its own texture asset, square and the same size and format
/// as the others. A sky with any face unset has no cubemap yet and draws
/// nothing. One per scene: when several are enabled, the renderer draws the
/// one on the lowest entity, so the choice holds from frame to frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
#[component(name = "SkyCubemap", enableable)]
#[serde(try_from = "SkyCubemapFields")]
pub struct SkyCubemap {
    /// The face seen looking along +X.
    pub positive_x: AssetId,
    /// The face seen looking along -X.
    pub negative_x: AssetId,
    /// The face seen looking along +Y, up.
    pub positive_y: AssetId,
    /// The face seen looking along -Y, down.
    pub negative_y: AssetId,
    /// The face seen looking along +Z.
    pub positive_z: AssetId,
    /// The face seen looking along -Z.
    pub negative_z: AssetId,
    /// Luminance of a face texel of one, cd/m^2.
    pub luminance: f32,
    /// Yaw in degrees around world +Y.
    pub rotation: f32,
}

impl Default for SkyCubemap {
    fn default() -> Self {
        Self {
            positive_x: AssetId::NIL,
            negative_x: AssetId::NIL,
            positive_y: AssetId::NIL,
            negative_y: AssetId::NIL,
            positive_z: AssetId::NIL,
            negative_z: AssetId::NIL,
            luminance: 1.0,
            rotation: 0.0,
        }
    }
}

/// A [`SkyCubemap`] field outside the values a sky accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidSkyCubemap {
    /// The offending field.
    pub field: &'static str,
    /// What the field must be.
    pub requirement: &'static str,
}

impl fmt::Display for InvalidSkyCubemap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SkyCubemap {} must be {}", self.field, self.requirement)
    }
}

impl std::error::Error for InvalidSkyCubemap {}

impl SkyCubemap {
    /// Check every field against what a sky accepts. Unset faces are
    /// accepted: they leave the sky without a cubemap.
    #[doc(hidden)]
    pub fn validate(&self) -> Result<(), InvalidSkyCubemap> {
        if !self.luminance.is_finite() || self.luminance < 0.0 {
            return Err(InvalidSkyCubemap {
                field: "luminance",
                requirement: "finite and non-negative",
            });
        }
        if !self.rotation.is_finite() {
            return Err(InvalidSkyCubemap {
                field: "rotation",
                requirement: "finite",
            });
        }
        Ok(())
    }

    /// The faces in cube layer order: +X, -X, +Y, -Y, +Z, -Z.
    #[doc(hidden)]
    pub fn faces(&self) -> [AssetId; 6] {
        [
            self.positive_x,
            self.negative_x,
            self.positive_y,
            self.negative_y,
            self.positive_z,
            self.negative_z,
        ]
    }

    /// The faces in cube layer order when all six are set.
    #[doc(hidden)]
    pub fn cubemap(&self) -> Option<[AssetId; 6]> {
        let faces = self.faces();
        (!faces.contains(&AssetId::NIL)).then_some(faces)
    }
}

/// The serialized form, defaulting each missing field and validated on the
/// way in, so a scene cannot load a sky the renderer would refuse.
#[derive(Deserialize)]
#[serde(default)]
struct SkyCubemapFields {
    positive_x: AssetId,
    negative_x: AssetId,
    positive_y: AssetId,
    negative_y: AssetId,
    positive_z: AssetId,
    negative_z: AssetId,
    luminance: f32,
    rotation: f32,
}

impl Default for SkyCubemapFields {
    fn default() -> Self {
        let SkyCubemap {
            positive_x,
            negative_x,
            positive_y,
            negative_y,
            positive_z,
            negative_z,
            luminance,
            rotation,
        } = SkyCubemap::default();
        Self {
            positive_x,
            negative_x,
            positive_y,
            negative_y,
            positive_z,
            negative_z,
            luminance,
            rotation,
        }
    }
}

impl TryFrom<SkyCubemapFields> for SkyCubemap {
    type Error = InvalidSkyCubemap;

    fn try_from(fields: SkyCubemapFields) -> Result<Self, Self::Error> {
        let sky = Self {
            positive_x: fields.positive_x,
            negative_x: fields.negative_x,
            positive_y: fields.positive_y,
            negative_y: fields.negative_y,
            positive_z: fields.positive_z,
            negative_z: fields.negative_z,
            luminance: fields.luminance,
            rotation: fields.rotation,
        };
        sky.validate()?;
        Ok(sky)
    }
}

#[cfg(test)]
#[path = "tests/sky_cubemap/mod.rs"]
mod tests;
