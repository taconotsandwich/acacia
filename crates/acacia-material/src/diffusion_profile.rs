//! Diffusion profiles: how light scatters under the surface of a
//! subsurface material, authored once and shared by every material that
//! scatters the same way.

use std::fmt;

use acacia_core::{Asset, Resource};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::{Vec2, Vec3};
use serde::Deserialize;

use crate::loader::decode_material_definition;

mod gpu;
mod sync;
pub(crate) use gpu::DiffusionProfileGpu;
mod table;
pub(crate) use sync::sync_diffusion_profiles;

pub use table::{DIFFUSION_PROFILE_ENERGY, DIFFUSION_PROFILE_SLOTS, DiffusionProfileTable, GpuDiffusionProfile};

/// How light scatters under a surface, authored as an `.acaciadata` file
/// with `type = "acacia.material.diffusionprofile"`.
///
/// Light that enters the surface spreads out under it along a Burley
/// normalized diffusion profile, `e^(-r/d) + e^(-r/(3d))` over the distance
/// `r` from where it entered, before it leaves again. Distances are metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiffusionProfile {
    /// How far each of red, green and blue scatters, as a fraction of
    /// [`scatter_distance`](Self::scatter_distance), each in `[0, 1]`.
    pub(crate) scatter_color: Vec3,
    /// The profile's scattering distance `d` for a channel whose
    /// [`scatter_color`](Self::scatter_color) is 1, m. Greater than zero.
    pub(crate) scatter_distance: f32,
    /// The colour light takes on passing through a thin part of the
    /// material, each channel in `[0, 1]`.
    pub(crate) transmission_tint: Vec3,
    /// Index of refraction of the material under the surface, in `[1, 2]`.
    pub(crate) ior: f32,
    /// The thinnest and the thickest the material is, m, which a thickness
    /// map's 0 and 1 stand for: `0 <= min <= max`.
    pub(crate) thickness_range: Vec2,
}

impl Resource for DiffusionProfile {}

impl Asset for DiffusionProfile {
    const TYPE_NAME: &'static str = "acacia.material.diffusionprofile";
}

impl Default for DiffusionProfile {
    fn default() -> Self {
        Self {
            scatter_color: Vec3::ONE,
            scatter_distance: 0.001,
            transmission_tint: Vec3::ONE,
            ior: 1.4,
            thickness_range: Vec2::new(0.0, 0.005),
        }
    }
}

/// A [`DiffusionProfile`] field outside the values a profile accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidDiffusionProfile {
    /// The offending field.
    pub field: &'static str,
    /// What the field must be.
    pub requirement: &'static str,
}

impl fmt::Display for InvalidDiffusionProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "diffusion profile {} must be {}", self.field, self.requirement)
    }
}

impl std::error::Error for InvalidDiffusionProfile {}

impl DiffusionProfile {
    pub fn scatter_color(&self) -> Vec3 {
        self.scatter_color
    }

    pub fn set_scatter_color(&mut self, scatter_color: Vec3) {
        self.scatter_color = scatter_color;
    }

    #[must_use]
    pub fn with_scatter_color(mut self, scatter_color: Vec3) -> Self {
        self.scatter_color = scatter_color;
        self
    }

    pub fn scatter_distance(&self) -> f32 {
        self.scatter_distance
    }

    pub fn set_scatter_distance(&mut self, scatter_distance: f32) {
        self.scatter_distance = scatter_distance;
    }

    #[must_use]
    pub fn with_scatter_distance(mut self, scatter_distance: f32) -> Self {
        self.scatter_distance = scatter_distance;
        self
    }

    pub fn transmission_tint(&self) -> Vec3 {
        self.transmission_tint
    }

    pub fn set_transmission_tint(&mut self, transmission_tint: Vec3) {
        self.transmission_tint = transmission_tint;
    }

    #[must_use]
    pub fn with_transmission_tint(mut self, transmission_tint: Vec3) -> Self {
        self.transmission_tint = transmission_tint;
        self
    }

    pub fn ior(&self) -> f32 {
        self.ior
    }

    pub fn set_ior(&mut self, ior: f32) {
        self.ior = ior;
    }

    #[must_use]
    pub fn with_ior(mut self, ior: f32) -> Self {
        self.ior = ior;
        self
    }

    pub fn thickness_range(&self) -> Vec2 {
        self.thickness_range
    }

    pub fn set_thickness_range(&mut self, thickness_range: Vec2) {
        self.thickness_range = thickness_range;
    }

    #[must_use]
    pub fn with_thickness_range(mut self, thickness_range: Vec2) -> Self {
        self.thickness_range = thickness_range;
        self
    }

    /// Check every field against what a profile accepts.
    pub(crate) fn validate(&self) -> Result<(), InvalidDiffusionProfile> {
        let fail = |field, requirement| Err(InvalidDiffusionProfile { field, requirement });
        let unit = |color: Vec3| color.is_finite() && color.min_element() >= 0.0 && color.max_element() <= 1.0;
        if !unit(self.scatter_color) {
            return fail("scatter_color", "finite, each channel between 0 and 1");
        }
        if !self.scatter_distance.is_finite() || self.scatter_distance <= 0.0 {
            return fail("scatter_distance", "finite and greater than zero");
        }
        if !unit(self.transmission_tint) {
            return fail("transmission_tint", "finite, each channel between 0 and 1");
        }
        if !(1.0..=2.0).contains(&self.ior) {
            return fail("ior", "between 1 and 2");
        }
        let thickness = self.thickness_range;
        if !thickness.is_finite() || thickness.x < 0.0 || thickness.y < thickness.x {
            return fail("thickness_range", "finite, with 0 <= min <= max");
        }
        Ok(())
    }

    /// The scattering distance `d` of red, green and blue, m.
    pub(crate) fn channel_distances(&self) -> Vec3 {
        self.scatter_color * self.scatter_distance
    }
}

/// The radius, m, within which a Burley profile of scattering distance `d`
/// m keeps `fraction` of the light it scatters.
///
/// This inverts the profile's cumulative distribution,
/// `1 - e^(-r/d) / 4 - 3 e^(-r/(3d)) / 4`: with `u = 1 - fraction` and
/// `y = e^(-r/(3d))`, it is the one real root of `y^3 + 3y = 4u`. A
/// `fraction` of 1 or more needs an infinite radius, and of 0 or less none.
pub fn burley_radius(fraction: f32, d: f32) -> f32 {
    let u = 1.0 - f64::from(fraction.clamp(0.0, 1.0));
    let c = (2.0 * u + (4.0 * u * u + 1.0).sqrt()).cbrt();
    let y = c - 1.0 / c;
    (-3.0 * f64::from(d) * y.ln()) as f32
}

/// The authored form: each missing field takes its default, and no field
/// other than the `type` header is accepted.
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct DiffusionProfileDef {
    #[serde(rename = "type")]
    _type_name: Option<String>,
    scatter_color: [f32; 3],
    scatter_distance: f32,
    transmission_tint: [f32; 3],
    ior: f32,
    thickness_range: [f32; 2],
}

impl Default for DiffusionProfileDef {
    fn default() -> Self {
        let profile = DiffusionProfile::default();
        Self {
            _type_name: None,
            scatter_color: profile.scatter_color.to_array(),
            scatter_distance: profile.scatter_distance,
            transmission_tint: profile.transmission_tint.to_array(),
            ior: profile.ior,
            thickness_range: profile.thickness_range.to_array(),
        }
    }
}

/// Loads `.acaciadata` files with header
/// `type = "acacia.material.diffusionprofile"` into a [`DiffusionProfile`],
/// refusing one with a field out of range.
pub struct DiffusionProfileLoader;

impl AssetLoader for DiffusionProfileLoader {
    type Asset = DiffusionProfile;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<DiffusionProfile, AssetError> {
        let def: DiffusionProfileDef = decode_material_definition(bytes)?;
        let profile = DiffusionProfile {
            scatter_color: Vec3::from_array(def.scatter_color),
            scatter_distance: def.scatter_distance,
            transmission_tint: Vec3::from_array(def.transmission_tint),
            ior: def.ior,
            thickness_range: Vec2::from_array(def.thickness_range),
        };
        profile
            .validate()
            .map_err(|invalid| AssetError::Deserialize(invalid.to_string()))?;
        Ok(profile)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[cfg(test)]
#[path = "tests/diffusion_profile/mod.rs"]
mod tests;
