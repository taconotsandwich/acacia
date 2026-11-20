use acacia_audio_core::{AudioError, BusId};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

pub const MAX_REVERB_ZONES: usize = 64;
pub const MAX_REVERB_BUSES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReverbZoneId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum ReverbZoneBounds {
    Sphere {
        center: Vec3,
        radius: f32,
    },
    Box {
        center: Vec3,
        half_extents: Vec3,
        rotation: Quat,
    },
}

impl Default for ReverbZoneBounds {
    fn default() -> Self {
        Self::Sphere {
            center: Vec3::ZERO,
            radius: 10.0,
        }
    }
}

impl ReverbZoneBounds {
    fn validate(self) -> Result<(), AudioError> {
        let valid = match self {
            Self::Sphere { center, radius } => {
                center.is_finite() && radius.is_finite() && radius > 0.0
            }
            Self::Box {
                center,
                half_extents,
                rotation,
            } => {
                center.is_finite()
                    && half_extents.is_finite()
                    && half_extents.min_element() > 0.0
                    && rotation.is_finite()
                    && rotation.as_dquat().length_squared() > 1e-24
            }
        };
        if valid {
            Ok(())
        } else {
            Err(invalid(
                "bounds must be finite with positive dimensions and a nonzero rotation",
            ))
        }
    }

    fn distance(self, position: Vec3) -> f64 {
        match self {
            Self::Sphere { center, radius } => {
                position.as_dvec3().distance(center.as_dvec3()) - f64::from(radius)
            }
            Self::Box {
                center,
                half_extents,
                rotation,
            } => {
                let local = rotation.as_dquat().normalize().conjugate()
                    * (position.as_dvec3() - center.as_dvec3());
                let outside = local.abs() - half_extents.as_dvec3();
                outside.max(glam::DVec3::ZERO).length() + outside.max_element().min(0.0)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReverbZone {
    pub bus: BusId,
    pub bounds: ReverbZoneBounds,
    pub level: f32,
    /// Distance outside the bounds over which the zone fades to zero.
    pub blend_distance: f32,
    pub priority: i32,
    pub listener_mask: u8,
    pub enabled: bool,
    /// Smooth changes to this zone's return gain on the DSP clock.
    pub fade_seconds: f32,
}

impl Default for ReverbZone {
    fn default() -> Self {
        Self {
            bus: BusId(0),
            bounds: Default::default(),
            level: 1.0,
            blend_distance: 5.0,
            priority: 0,
            listener_mask: u8::MAX,
            enabled: true,
            fade_seconds: 0.05,
        }
    }
}

impl ReverbZone {
    pub fn validate(self) -> Result<(), AudioError> {
        self.bounds.validate()?;
        if !self.level.is_finite()
            || self.level < 0.0
            || !self.blend_distance.is_finite()
            || self.blend_distance < 0.0
            || !self.fade_seconds.is_finite()
            || !(0.0..=60.0).contains(&self.fade_seconds)
        {
            return Err(invalid(
                "level and blend distance must be finite and nonnegative; fade seconds must be in 0..=60",
            ));
        }
        Ok(())
    }

    pub(crate) fn weight(self, position: Vec3, listener: usize) -> f64 {
        if !self.enabled || self.listener_mask & (1 << listener) == 0 || !position.is_finite() {
            return 0.0;
        }
        let distance = self.bounds.distance(position);
        if distance <= 0.0 {
            1.0
        } else if self.blend_distance == 0.0 {
            0.0
        } else {
            (1.0 - distance / f64::from(self.blend_distance)).clamp(0.0, 1.0)
        }
    }
}

pub fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "reverb zone",
        reason,
    }
}

pub mod runtime;
pub use runtime::{PreparedReverbZones, PreparedReverbZonesInternal};

#[cfg(test)]
#[path = "tests/reverb_zones.rs"]
mod tests;

mod recorded;
pub use recorded::{RecordedReverbZones, RecordedReverbZonesInternal};
