//! The cubemap sky a scene authors.

use acacia_core::{AssetId, AssetRef};
use acacia_ecs::Component;
use acacia_image::Texture;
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
    pub(crate) positive_x: AssetId,
    /// The face seen looking along -X.
    pub(crate) negative_x: AssetId,
    /// The face seen looking along +Y, up.
    pub(crate) positive_y: AssetId,
    /// The face seen looking along -Y, down.
    pub(crate) negative_y: AssetId,
    /// The face seen looking along +Z.
    pub(crate) positive_z: AssetId,
    /// The face seen looking along -Z.
    pub(crate) negative_z: AssetId,
    /// Luminance of a face texel of one, cd/m^2.
    pub(crate) luminance: f32,
    /// Yaw in radians around world +Y.
    pub(crate) rotation: f32,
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("SkyCubemap {field} must be {requirement}")]
#[non_exhaustive]
pub struct InvalidSkyCubemap {
    /// The offending field.
    pub field: &'static str,
    /// What the field must be.
    pub requirement: &'static str,
}

impl SkyCubemap {
    pub fn positive_x(&self) -> AssetRef<Texture> {
        AssetRef::new(self.positive_x)
    }

    pub fn set_positive_x(&mut self, positive_x: AssetRef<Texture>) {
        self.positive_x = positive_x.id();
    }

    #[must_use]
    pub fn with_positive_x(mut self, positive_x: AssetRef<Texture>) -> Self {
        self.positive_x = positive_x.id();
        self
    }

    pub fn negative_x(&self) -> AssetRef<Texture> {
        AssetRef::new(self.negative_x)
    }

    pub fn set_negative_x(&mut self, negative_x: AssetRef<Texture>) {
        self.negative_x = negative_x.id();
    }

    #[must_use]
    pub fn with_negative_x(mut self, negative_x: AssetRef<Texture>) -> Self {
        self.negative_x = negative_x.id();
        self
    }

    pub fn positive_y(&self) -> AssetRef<Texture> {
        AssetRef::new(self.positive_y)
    }

    pub fn set_positive_y(&mut self, positive_y: AssetRef<Texture>) {
        self.positive_y = positive_y.id();
    }

    #[must_use]
    pub fn with_positive_y(mut self, positive_y: AssetRef<Texture>) -> Self {
        self.positive_y = positive_y.id();
        self
    }

    pub fn negative_y(&self) -> AssetRef<Texture> {
        AssetRef::new(self.negative_y)
    }

    pub fn set_negative_y(&mut self, negative_y: AssetRef<Texture>) {
        self.negative_y = negative_y.id();
    }

    #[must_use]
    pub fn with_negative_y(mut self, negative_y: AssetRef<Texture>) -> Self {
        self.negative_y = negative_y.id();
        self
    }

    pub fn positive_z(&self) -> AssetRef<Texture> {
        AssetRef::new(self.positive_z)
    }

    pub fn set_positive_z(&mut self, positive_z: AssetRef<Texture>) {
        self.positive_z = positive_z.id();
    }

    #[must_use]
    pub fn with_positive_z(mut self, positive_z: AssetRef<Texture>) -> Self {
        self.positive_z = positive_z.id();
        self
    }

    pub fn negative_z(&self) -> AssetRef<Texture> {
        AssetRef::new(self.negative_z)
    }

    pub fn set_negative_z(&mut self, negative_z: AssetRef<Texture>) {
        self.negative_z = negative_z.id();
    }

    #[must_use]
    pub fn with_negative_z(mut self, negative_z: AssetRef<Texture>) -> Self {
        self.negative_z = negative_z.id();
        self
    }

    pub fn luminance(&self) -> f32 {
        self.luminance
    }

    pub fn set_luminance(&mut self, luminance: f32) -> Result<(), InvalidSkyCubemap> {
        self.replace(Self {
            luminance,
            ..self.clone()
        })
    }

    pub fn with_luminance(mut self, luminance: f32) -> Result<Self, InvalidSkyCubemap> {
        self.set_luminance(luminance)?;
        Ok(self)
    }

    pub fn rotation(&self) -> f32 {
        self.rotation
    }

    pub fn set_rotation(&mut self, rotation: f32) -> Result<(), InvalidSkyCubemap> {
        self.replace(Self {
            rotation,
            ..self.clone()
        })
    }

    pub fn with_rotation(mut self, rotation: f32) -> Result<Self, InvalidSkyCubemap> {
        self.set_rotation(rotation)?;
        Ok(self)
    }

    /// Take `next` when every field of it is accepted, else change nothing.
    fn replace(&mut self, next: Self) -> Result<(), InvalidSkyCubemap> {
        next.validate()?;
        *self = next;
        Ok(())
    }

    /// Check every field against what a sky accepts. Unset faces are
    /// accepted: they leave the sky without a cubemap.
    pub(crate) fn validate(&self) -> Result<(), InvalidSkyCubemap> {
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
    pub(crate) fn faces(&self) -> [AssetId; 6] {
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
    pub(crate) fn cubemap(&self) -> Option<[AssetId; 6]> {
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
