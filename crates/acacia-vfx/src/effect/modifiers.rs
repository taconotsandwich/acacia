//! What happens to particles while they live.
//!
//! Documented in full on [`ModifierDesc`].

use acacia_core::{Vector2Int, Vector3};
use serde::{Deserialize, Serialize};

use super::lifecycle::SimulationSpace;
use crate::value::ParticleValue;
use crate::value::color::ParticleColor;
use acacia_curve::Curve;

/// One modifier: what happens to particles while they live.
///
/// Modifiers run in the order they are listed. Velocity modifiers (gravity,
/// forces, noise, drag, the speed limit) change a particle's velocity in that
/// order, so drag after gravity behaves differently from gravity after drag.
/// `VelocityOverLifetime` and per-frame `InheritVelocity` add an *offset* to
/// the motion instead: they move the particle without changing the velocity
/// the other modifiers see, so their effect does not depend on the frame rate.
/// Size and color modifiers multiply the particle's start values and a
/// rotation modifier adds to its start rotation, so their order never matters.
///
/// Every modifier value is sampled at the particle's normalized age.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
#[non_exhaustive]
pub enum ModifierDesc {
    /// See [`GravityModifier`].
    Gravity(GravityModifier),
    /// See [`ForceModifier`].
    ForceOverLifetime(ForceModifier),
    /// See [`VelocityModifier`].
    VelocityOverLifetime(VelocityModifier),
    /// See [`NoiseModifier`].
    Noise(NoiseModifier),
    /// See [`DragModifier`].
    LinearDrag(DragModifier),
    /// See [`LimitVelocityModifier`].
    LimitVelocity(LimitVelocityModifier),
    /// See [`InheritVelocityModifier`].
    InheritVelocity(InheritVelocityModifier),
    /// See [`ColorModifier`].
    ColorOverLifetime(ColorModifier),
    /// See [`SizeModifier`].
    SizeOverLifetime(SizeModifier),
    /// See [`RotationModifier`].
    RotationOverLifetime(RotationModifier),
    /// See [`TextureSheetModifier`].
    TextureSheetAnimation(TextureSheetModifier),
}

impl ModifierDesc {
    /// The `type` name the modifier is authored with.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Gravity(_) => "Gravity",
            Self::ForceOverLifetime(_) => "ForceOverLifetime",
            Self::VelocityOverLifetime(_) => "VelocityOverLifetime",
            Self::Noise(_) => "Noise",
            Self::LinearDrag(_) => "LinearDrag",
            Self::LimitVelocity(_) => "LimitVelocity",
            Self::InheritVelocity(_) => "InheritVelocity",
            Self::ColorOverLifetime(_) => "ColorOverLifetime",
            Self::SizeOverLifetime(_) => "SizeOverLifetime",
            Self::RotationOverLifetime(_) => "RotationOverLifetime",
            Self::TextureSheetAnimation(_) => "TextureSheetAnimation",
        }
    }
}

macro_rules! modifier_from {
    ($($variant:ident($ty:ident)),* $(,)?) => {
        $(impl From<$ty> for ModifierDesc {
            fn from(modifier: $ty) -> Self {
                Self::$variant(modifier)
            }
        })*
    };
}

modifier_from!(
    Gravity(GravityModifier),
    ForceOverLifetime(ForceModifier),
    VelocityOverLifetime(VelocityModifier),
    Noise(NoiseModifier),
    LinearDrag(DragModifier),
    LimitVelocity(LimitVelocityModifier),
    InheritVelocity(InheritVelocityModifier),
    ColorOverLifetime(ColorModifier),
    SizeOverLifetime(SizeModifier),
    RotationOverLifetime(RotationModifier),
    TextureSheetAnimation(TextureSheetModifier),
);

fn earth_gravity() -> ParticleValue<Vector3> {
    ParticleValue::Constant(Vector3::new(0.0, -9.81, 0.0))
}

/// A world-space acceleration: `velocity += acceleration * dt`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct GravityModifier {
    /// Acceleration in world units per second squared.
    #[serde(default = "earth_gravity")]
    pub acceleration: ParticleValue<Vector3>,
}

impl GravityModifier {
    /// Gravity with the given acceleration.
    pub fn new(acceleration: impl Into<ParticleValue<Vector3>>) -> Self {
        Self {
            acceleration: acceleration.into(),
        }
    }
}

impl Default for GravityModifier {
    fn default() -> Self {
        Self {
            acceleration: earth_gravity(),
        }
    }
}

/// An acceleration in a chosen space: `velocity += force * dt`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct ForceModifier {
    /// Acceleration in units per second squared.
    pub force: ParticleValue<Vector3>,
    /// The frame `force` is expressed in.
    pub space: SimulationSpace,
}

impl ForceModifier {
    /// A world-space force.
    pub fn new(force: impl Into<ParticleValue<Vector3>>) -> Self {
        Self {
            force: force.into(),
            space: SimulationSpace::World,
        }
    }
}

/// A velocity offset: the particle moves by `velocity * dt` on top of its own
/// velocity, which is left unchanged.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct VelocityModifier {
    /// Offset velocity in units per second.
    pub velocity: ParticleValue<Vector3>,
    /// The frame `velocity` is expressed in.
    pub space: SimulationSpace,
}

impl VelocityModifier {
    /// A world-space velocity offset.
    pub fn new(velocity: impl Into<ParticleValue<Vector3>>) -> Self {
        Self {
            velocity: velocity.into(),
            space: SimulationSpace::World,
        }
    }
}

fn one() -> ParticleValue<f32> {
    ParticleValue::Constant(1.0)
}

fn unit() -> f32 {
    1.0
}

fn one_octave() -> u32 {
    1
}

/// Curl-noise turbulence: `velocity += curl(position * frequency + time *
/// scroll_speed) * amplitude * dt`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct NoiseModifier {
    /// Peak acceleration contributed by the field.
    #[serde(default = "one")]
    pub amplitude: ParticleValue<f32>,
    /// Spatial frequency; larger values give a finer field.
    #[serde(default = "unit")]
    pub frequency: f32,
    /// Fractal octaves summed into the field (`1..=8`).
    #[serde(default = "one_octave")]
    pub octaves: u32,
    /// How fast the field scrolls over time.
    pub scroll_speed: f32,
}

impl Default for NoiseModifier {
    fn default() -> Self {
        Self {
            amplitude: one(),
            frequency: 1.0,
            octaves: 1,
            scroll_speed: 0.0,
        }
    }
}

/// Velocity damping: `velocity *= clamp(1 - drag * dt, 0, 1)`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct DragModifier {
    /// Drag coefficient per second.
    pub drag: ParticleValue<f32>,
}

impl DragModifier {
    /// Drag with the given coefficient.
    pub fn new(drag: impl Into<ParticleValue<f32>>) -> Self {
        Self { drag: drag.into() }
    }
}

/// A speed limit: speed above `max_speed` eases toward it by `damping`
/// (`1` clamps hard).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct LimitVelocityModifier {
    /// The speed limit.
    #[serde(default = "one")]
    pub max_speed: ParticleValue<f32>,
    /// How much of the excess speed is removed each step, in `[0, 1]`.
    #[serde(default = "unit")]
    pub damping: f32,
}

impl Default for LimitVelocityModifier {
    fn default() -> Self {
        Self {
            max_speed: one(),
            damping: 1.0,
        }
    }
}

/// When a particle takes on the emitter's velocity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum InheritModeDesc {
    /// Once, at spawn: the particle keeps the emitter's velocity at birth.
    #[default]
    Initial,
    /// Continuously: the particle moves with the emitter's current velocity
    /// as an offset (see [`ModifierDesc`]).
    Current,
}

/// Inherit a fraction of the emitter's world-space velocity. Has no effect in
/// [`SimulationSpace::Local`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct InheritVelocityModifier {
    /// Fraction of the emitter velocity inherited.
    #[serde(default = "one")]
    pub factor: ParticleValue<f32>,
    /// When the velocity is inherited.
    pub mode: InheritModeDesc,
}

impl Default for InheritVelocityModifier {
    fn default() -> Self {
        Self {
            factor: one(),
            mode: InheritModeDesc::Initial,
        }
    }
}

/// Multiply the start color over the particle's life.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct ColorModifier {
    /// The color multiplier.
    pub color: ParticleColor,
}

impl ColorModifier {
    /// A color multiplier.
    pub fn new(color: impl Into<ParticleColor>) -> Self {
        Self { color: color.into() }
    }
}

/// Multiply the start size over the particle's life.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct SizeModifier {
    /// The size multiplier.
    #[serde(default = "one")]
    pub size: ParticleValue<f32>,
}

impl SizeModifier {
    /// A size multiplier.
    pub fn new(size: impl Into<ParticleValue<f32>>) -> Self {
        Self { size: size.into() }
    }
}

impl Default for SizeModifier {
    fn default() -> Self {
        Self { size: one() }
    }
}

/// Add to the start rotation over the particle's life (radians).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct RotationModifier {
    /// The rotation offset in radians.
    pub rotation: ParticleValue<f32>,
}

impl RotationModifier {
    /// A rotation offset.
    pub fn new(rotation: impl Into<ParticleValue<f32>>) -> Self {
        Self {
            rotation: rotation.into(),
        }
    }
}

fn linear_playback() -> ParticleValue<f32> {
    ParticleValue::curve(Curve::from_pairs([(0.0, 0.0), (1.0, 1.0)]).expect("two ordered keys"))
}

fn one_grid() -> Vector2Int {
    Vector2Int::ONE
}

fn one_cycle() -> u32 {
    1
}

/// Play a sprite sheet over the particle's life.
///
/// The texture is a grid of `grid.x` columns by `grid.y` rows read left to
/// right, top to bottom. `frame` (in `[0, 1]`) picks how far through the sheet
/// the particle is, `cycles` times per life.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct TextureSheetModifier {
    /// Columns and rows in the sheet.
    #[serde(default = "one_grid")]
    pub grid: Vector2Int,
    /// Playback progress through the sheet, in `[0, 1]`.
    #[serde(default = "linear_playback")]
    pub frame: ParticleValue<f32>,
    /// Times the sheet plays per life.
    #[serde(default = "one_cycle")]
    pub cycles: u32,
}

impl TextureSheetModifier {
    /// Play a `grid` sheet once per life at a constant rate.
    pub fn new(grid: Vector2Int) -> Self {
        Self {
            grid,
            ..Self::default()
        }
    }
}

impl Default for TextureSheetModifier {
    fn default() -> Self {
        Self {
            grid: one_grid(),
            frame: linear_playback(),
            cycles: 1,
        }
    }
}
