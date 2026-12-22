//! Engine-internal helpers and validated check/apply hooks for `acacia-water`.

use acacia_core::Entity;
use glam::Vec3;

pub use crate::buoyancy::InvalidBuoyancy;
use crate::buoyancy::{Buoyancy, FloatingBody, WaterPush};
use crate::spectrum::WaveSpectrum;
pub use crate::surface::InvalidWaterSurface;
use crate::surface::{WaterKind, WaterSurface};
use crate::surfaces::Water;

/// The kind's index on the C ABI boundary (`0` ocean, `1` lake).
pub fn water_kind_index(kind: WaterKind) -> u32 {
    match kind {
        WaterKind::Ocean => 0,
        WaterKind::Lake => 1,
    }
}

/// The kind corresponding to `index` on the C ABI boundary.
pub fn water_kind_from_index(index: u32) -> Option<WaterKind> {
    match index {
        0 => Some(WaterKind::Ocean),
        1 => Some(WaterKind::Lake),
        _ => None,
    }
}

/// Check every field of `surface` against what the waves accept.
pub fn validate_water_surface(surface: &WaterSurface) -> Result<(), InvalidWaterSurface> {
    surface.validate_fields()
}

/// Check a replacement `WaterSurface` value for an existing component.
pub fn check_replace_water_surface(
    _current: &WaterSurface,
    next: WaterSurface,
) -> Result<WaterSurface, InvalidWaterSurface> {
    next.validate_fields()?;
    Ok(next)
}

/// Replace `target` with a validated `WaterSurface`.
pub fn apply_replace_water_surface(target: &mut WaterSurface, validated: WaterSurface) {
    *target = validated;
}

/// The wave spectrum the wind raises on `surface`.
pub fn water_surface_spectrum(surface: &WaterSurface) -> WaveSpectrum {
    surface.wave_spectrum()
}

/// Check every field of `buoyancy` against what the water accepts.
pub fn validate_buoyancy(buoyancy: &Buoyancy) -> Result<(), InvalidBuoyancy> {
    buoyancy.validate_fields()
}

/// Check a replacement `Buoyancy` value for an existing component.
pub fn check_replace_buoyancy(_current: &Buoyancy, next: Buoyancy) -> Result<Buoyancy, InvalidBuoyancy> {
    next.validate_fields()?;
    Ok(next)
}

/// Replace `target` with a validated `Buoyancy`.
pub fn apply_replace_buoyancy(target: &mut Buoyancy, validated: Buoyancy) {
    *target = validated;
}

/// Compute the impulses `water` applies to `body` over a fixed step of `dt`
/// seconds under `gravity`.
pub fn buoyancy_pushes(
    buoyancy: &Buoyancy,
    body: &FloatingBody,
    water: &Water,
    gravity: Vec3,
    dt: f32,
) -> Vec<WaterPush> {
    buoyancy.compute_pushes(body, water, gravity, dt)
}

/// Place `surfaces` in `water`, each an entity, its authored surface and its
/// world position, and move their waves to `time` s, as the fixed step does.
pub fn water_place<'a>(
    water: &mut Water,
    surfaces: impl IntoIterator<Item = (Entity, &'a WaterSurface, Vec3)>,
    time: f64,
) {
    water.place(surfaces, time);
}
