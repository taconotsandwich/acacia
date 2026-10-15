//! How particles are drawn.

use acacia_core::AssetRef;
use acacia_image::Texture;
use serde::{Deserialize, Serialize};

use super::shape::MeshRef;
use crate::value::ParticleValue;

/// The geometry each particle draws as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum RenderMode {
    /// A camera-facing quad.
    #[default]
    Billboard,
    /// A quad stretched along the particle's velocity (sparks, rain).
    StretchedBillboard,
    /// The effect's mesh, one instance per particle.
    Mesh,
    /// A ribbon through the particle's recent positions.
    Trail,
}

/// How a particle's color combines with what is behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum BlendMode {
    /// Standard transparency: `src * a + dst * (1 - a)`.
    #[default]
    Alpha,
    /// Light-like: `src * a + dst`. Order-independent.
    Additive,
    /// Premultiplied transparency: `src + dst * (1 - a)`.
    Premultiplied,
    /// Darkening: `src * dst`. Order-independent.
    Multiply,
}

impl BlendMode {
    /// Whether the result depends on the order particles are drawn in.
    pub fn is_order_dependent(self) -> bool {
        matches!(self, Self::Alpha | Self::Premultiplied)
    }
}

/// The order an emitter's particles are drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SortMode {
    /// Storage order (cheapest; right for order-independent blending).
    #[default]
    None,
    /// Farthest from the camera first.
    ByDistance,
    /// Oldest first, so newer particles draw on top.
    OldestFirst,
    /// Youngest first, so older particles draw on top.
    YoungestFirst,
}

fn one() -> f32 {
    1.0
}

/// How a stretched billboard lengthens: its length is
/// `size * (length_scale + speed * velocity_scale)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct StretchConfig {
    /// Length in multiples of the particle size, before speed.
    #[serde(default = "one")]
    pub length_scale: f32,
    /// Extra length in multiples of size per unit of speed.
    pub velocity_scale: f32,
}

impl Default for StretchConfig {
    fn default() -> Self {
        Self {
            length_scale: 1.0,
            velocity_scale: 0.1,
        }
    }
}

fn default_trail_lifetime() -> f32 {
    0.15
}

fn full_width() -> ParticleValue<f32> {
    ParticleValue::Constant(1.0)
}

/// How a trail ribbon is built. Its alpha fades from the particle's own at
/// the head to zero at the tail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct TrailConfig {
    /// Seconds of history the ribbon spans; samples are taken at fixed
    /// intervals of this time, so the ribbon looks the same at any frame rate.
    #[serde(default = "default_trail_lifetime")]
    pub lifetime: f32,
    /// Width in multiples of the particle size, sampled along the ribbon from
    /// head (`0`) to tail (`1`).
    #[serde(default = "full_width")]
    pub width: ParticleValue<f32>,
}

impl Default for TrailConfig {
    fn default() -> Self {
        Self {
            lifetime: default_trail_lifetime(),
            width: full_width(),
        }
    }
}

/// Everything about drawing an effect's particles.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct RenderConfig {
    /// The geometry each particle draws as.
    pub mode: RenderMode,
    /// How particles blend with the scene.
    pub blend: BlendMode,
    /// The order the emitter's particles draw in.
    pub sort: SortMode,
    /// The texture sampled across each particle; nil draws solid color.
    #[serde(skip_serializing_if = "is_nil_texture")]
    pub texture: AssetRef<Texture>,
    /// The mesh drawn by [`RenderMode::Mesh`].
    #[serde(skip_serializing_if = "MeshRef::is_nil")]
    pub mesh: MeshRef,
    /// Stretched-billboard shape.
    pub stretch: StretchConfig,
    /// Trail ribbon shape.
    pub trail: TrailConfig,
}

fn is_nil_texture(texture: &AssetRef<Texture>) -> bool {
    texture.is_nil()
}
