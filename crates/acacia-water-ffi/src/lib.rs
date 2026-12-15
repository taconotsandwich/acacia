//! FFI exports for the water components acacia-water owns.
//!
//! A script reads and writes a [`WaterSurface`] or a [`Buoyancy`] whole,
//! as one plain struct, through
//! [`acacia_scripting_core::scripted_component`].
//!
//! Sampling reads the [`acacia_water::WaterSurfaces`] the last fixed step
//! left, so a surface a script edits moves the water from the next fixed step
//! on.
//!
//! The descriptors these are generated from live beside them in
//! `api/water.toml`, registered with acacia-bindgen through
//! `API_SOURCE_DIRS`. The table below is this crate's side of the
//! [`acacia_scripting_core::domain_ffi`] contract.

use acacia_scripting_core::abi::{self, In, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::scripted_component::{ScriptedComponent, get_component, set_component};
use acacia_scripting_core::{FfiEntity, FfiVec2, FfiVec3, StatusCode, report};
use acacia_water::{Buoyancy, Water, WaterKind, WaterSample, WaterSurface};
use glam::{Vec2, Vec3};

mod component_probe;

impl ScriptedComponent for FfiWaterSurface {
    type Component = WaterSurface;
    const OVERLAY: &'static str = "acacia.water.WaterSurface";
    const MISSING: &'static str = "entity does not have a WaterSurface component";
}

impl ScriptedComponent for FfiBuoyancy {
    type Component = Buoyancy;
    const OVERLAY: &'static str = "acacia.water.Buoyancy";
    const MISSING: &'static str = "entity does not have a Buoyancy component";
}

/// The FFI form of [`WaterSurface`], field for field; `kind` is the
/// [`WaterKind::index`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiWaterSurface {
    pub kind: u32,
    pub wind_speed: f32,
    pub wind_direction: f32,
    pub fetch: f32,
    pub choppiness: f32,
    pub seed: u32,
    pub absorption: FfiVec3,
    pub scattering: FfiVec3,
    pub footprint: FfiVec2,
}

/// The FFI form of [`WaterSample`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiWaterSample {
    pub height: f32,
    pub normal: FfiVec3,
    pub error_bound: f32,
}

fn ffi_vec3(v: Vec3) -> FfiVec3 {
    FfiVec3 { x: v.x, y: v.y, z: v.z }
}

fn vec3(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

impl From<&WaterSurface> for FfiWaterSurface {
    fn from(surface: &WaterSurface) -> Self {
        Self {
            kind: surface.kind.index(),
            wind_speed: surface.wind_speed,
            wind_direction: surface.wind_direction,
            fetch: surface.fetch,
            choppiness: surface.choppiness,
            seed: surface.seed,
            absorption: ffi_vec3(surface.absorption),
            scattering: ffi_vec3(surface.scattering),
            footprint: FfiVec2 {
                x: surface.footprint.x,
                y: surface.footprint.y,
            },
        }
    }
}

impl TryFrom<FfiWaterSurface> for WaterSurface {
    type Error = String;

    /// The surface `data` describes, checked the way a scene load checks it.
    fn try_from(data: FfiWaterSurface) -> Result<Self, Self::Error> {
        let kind = WaterKind::from_index(data.kind)
            .ok_or_else(|| "WaterSurface kind must be 0 (ocean) or 1 (lake)".to_string())?;
        let surface = Self {
            kind,
            wind_speed: data.wind_speed,
            wind_direction: data.wind_direction,
            fetch: data.fetch,
            choppiness: data.choppiness,
            seed: data.seed,
            absorption: vec3(data.absorption),
            scattering: vec3(data.scattering),
            footprint: Vec2::new(data.footprint.x, data.footprint.y),
        };
        surface.validate().map_err(|invalid| invalid.to_string())?;
        Ok(surface)
    }
}

impl From<WaterSample> for FfiWaterSample {
    fn from(sample: WaterSample) -> Self {
        Self {
            height: sample.height,
            normal: ffi_vec3(sample.normal),
            error_bound: sample.error_bound,
        }
    }
}

/// The FFI form of [`Buoyancy`], field for field.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiBuoyancy {
    pub center: FfiVec3,
    pub size: FfiVec3,
    pub resolution: u32,
    pub water_density: f32,
    pub drag: f32,
}

impl From<&Buoyancy> for FfiBuoyancy {
    fn from(buoyancy: &Buoyancy) -> Self {
        Self {
            center: ffi_vec3(buoyancy.center),
            size: ffi_vec3(buoyancy.size),
            resolution: buoyancy.resolution,
            water_density: buoyancy.water_density,
            drag: buoyancy.drag,
        }
    }
}

impl TryFrom<FfiBuoyancy> for Buoyancy {
    type Error = String;

    /// The buoyancy `data` describes, checked the way a scene load checks it.
    fn try_from(data: FfiBuoyancy) -> Result<Self, Self::Error> {
        let buoyancy = Self {
            center: vec3(data.center),
            size: vec3(data.size),
            resolution: data.resolution,
            water_density: data.water_density,
            drag: data.drag,
        };
        buoyancy.validate().map_err(|invalid| invalid.to_string())?;
        Ok(buoyancy)
    }
}

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

/// Read the entity's [`WaterSurface`] into `out_data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_water_surface_get(entity: FfiEntity, out_data: Out<'_, FfiWaterSurface>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| get_component(entity, out_data))
}

/// Replace the entity's [`WaterSurface`] with `data`, after checking it
/// the way a scene load does.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_water_surface_set(entity: FfiEntity, data: In<'_, FfiWaterSurface>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| set_component(entity, data, WaterSurface::try_from))
}

/// Read the entity's [`Buoyancy`] into `out_data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_water_buoyancy_get(entity: FfiEntity, out_data: Out<'_, FfiBuoyancy>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| get_component(entity, out_data))
}

/// Replace the entity's [`Buoyancy`] with `data`, after checking it the
/// way a scene load does.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_water_buoyancy_set(entity: FfiEntity, data: In<'_, FfiBuoyancy>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| set_component(entity, data, Buoyancy::try_from))
}

/// Sample the water over each of `count` world `positions`: where water
/// covers a position its sample goes to `out_samples` and byte 1 to
/// `out_found`; elsewhere `out_found` is 0 and the sample is left
/// untouched.
///
/// # Safety
///
/// For a non-zero `count`, `positions` must be valid for `count` reads and
/// `out_samples` and `out_found` for `count` writes. The buffers must not
/// overlap one another.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_water_sample(
    positions: *const FfiVec3,
    out_samples: *mut FfiWaterSample,
    out_found: *mut u8,
    count: usize,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `positions` as `count` readable positions.
        let positions = match unsafe { abi::slice(positions, count) } {
            Ok(positions) => positions,
            Err(err) => return report("positions", err),
        };
        // SAFETY: C# passes `out_samples` as `count` writable samples that no
        // other buffer overlaps.
        let out_samples = match unsafe { abi::out_slice(out_samples, count) } {
            Ok(out) => out,
            Err(err) => return report("out_samples", err),
        };
        // SAFETY: C# passes `out_found` as `count` writable bytes that no other
        // buffer overlaps.
        let out_found = match unsafe { abi::out_slice(out_found, count) } {
            Ok(out) => out,
            Err(err) => return report("out_found", err),
        };
        if positions.is_empty() {
            return StatusCode::Ok;
        }
        read_world(|world| {
            let outputs = out_samples.iter_mut().zip(out_found.iter_mut());
            for (position, (out_sample, out_found)) in positions.iter().zip(outputs) {
                let hit = Water::try_sample(world, vec3(*position));
                out_found.write(u8::from(hit.is_some()));
                if let Some(hit) = hit {
                    out_sample.write(FfiWaterSample::from(hit));
                }
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "water",
    exports: [
        acacia_water_surface_get,
        acacia_water_surface_set,
        acacia_water_buoyancy_get,
        acacia_water_buoyancy_set,
        acacia_water_sample,
    ],
}

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;
