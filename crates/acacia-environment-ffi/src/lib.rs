//! FFI exports for the environment components acacia-environment owns.
//!
//! A script reads and writes an [`Atmosphere`] or a [`SkyCubemap`] whole,
//! as one plain struct, the way a light is edited, through
//! [`acacia_scripting_core::scripted_component`].
//!
//! The descriptors these are generated from live beside them in
//! `api/environment.toml`, registered with acacia-bindgen through
//! `API_SOURCE_DIRS`. The table below is this crate's side of the
//! [`acacia_scripting_core::domain_ffi`] contract:
//! `tests/integration/main.rs` asserts it names every export this crate
//! declares.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, AssetRef};
use acacia_environment::engine::AtmosphereFields;
use acacia_environment::{Atmosphere, InvalidAtmosphere, InvalidSkyCubemap, SkyCubemap};
use acacia_ffi_abi::{In, Out};
use acacia_scripting_core::scripted_component::{ScriptedComponent, get_component, set_component};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};
use glam::Vec3;
use uuid::Uuid;

mod clouds;
pub use clouds::{FfiVolumetricClouds, acacia_environment_clouds_get, acacia_environment_clouds_set};

mod component_probe;

mod fog;
pub use fog::{FfiVolumetricFog, acacia_environment_fog_get, acacia_environment_fog_set};

mod medium;
pub use medium::{
    FfiAtmosphereMedium, FfiMediumSample, acacia_environment_atmosphere_medium,
    acacia_environment_medium_distance_to_ground, acacia_environment_medium_distance_to_top,
    acacia_environment_medium_earth, acacia_environment_medium_mie_density, acacia_environment_medium_optical_depth,
    acacia_environment_medium_ozone_density, acacia_environment_medium_ray_hits_ground,
    acacia_environment_medium_rayleigh_density, acacia_environment_medium_sample, acacia_environment_medium_thickness,
    acacia_environment_medium_transmittance, acacia_environment_medium_transmittance_to_top,
    acacia_environment_mie_phase, acacia_environment_rayleigh_phase,
};

impl ScriptedComponent for FfiAtmosphere {
    type Component = Atmosphere;
    const OVERLAY: &'static str = "acacia.environment.Atmosphere";
    const MISSING: &'static str = "entity does not have an Atmosphere component";
}

impl ScriptedComponent for FfiSkyCubemap {
    type Component = SkyCubemap;
    const OVERLAY: &'static str = "acacia.environment.SkyCubemap";
    const MISSING: &'static str = "entity does not have a SkyCubemap component";
}

/// The FFI form of [`Atmosphere`], field for field.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiAtmosphere {
    pub sea_level: f32,
    pub planet_radius: f32,
    pub thickness: f32,
    pub rayleigh: FfiVec3,
    pub mie: FfiVec3,
    pub ozone: FfiVec3,
    pub haze: f32,
    pub ground_albedo: FfiVec3,
}

pub(crate) fn ffi_vec3(v: Vec3) -> FfiVec3 {
    FfiVec3 { x: v.x, y: v.y, z: v.z }
}

pub(crate) fn vec3(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

impl From<&Atmosphere> for FfiAtmosphere {
    fn from(atmosphere: &Atmosphere) -> Self {
        Self {
            sea_level: atmosphere.sea_level(),
            planet_radius: atmosphere.planet_radius(),
            thickness: atmosphere.thickness(),
            rayleigh: ffi_vec3(atmosphere.rayleigh().to_glam()),
            mie: ffi_vec3(atmosphere.mie().to_glam()),
            ozone: ffi_vec3(atmosphere.ozone().to_glam()),
            haze: atmosphere.haze(),
            ground_albedo: ffi_vec3(atmosphere.ground_albedo().to_glam()),
        }
    }
}

impl TryFrom<FfiAtmosphere> for Atmosphere {
    type Error = InvalidAtmosphere;

    /// The component `data` describes, checked the way a scene load checks it.
    fn try_from(data: FfiAtmosphere) -> Result<Self, Self::Error> {
        AtmosphereFields {
            sea_level: data.sea_level,
            planet_radius: data.planet_radius,
            thickness: data.thickness,
            rayleigh: vec3(data.rayleigh).to_script(),
            mie: vec3(data.mie).to_script(),
            ozone: vec3(data.ozone).to_script(),
            haze: data.haze,
            ground_albedo: vec3(data.ground_albedo).to_script(),
        }
        .try_into()
    }
}

/// The FFI form of [`SkyCubemap`], field for field. A face crosses as its
/// asset id's bytes, all zero for an unset face.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiSkyCubemap {
    pub positive_x: [u8; 16],
    pub negative_x: [u8; 16],
    pub positive_y: [u8; 16],
    pub negative_y: [u8; 16],
    pub positive_z: [u8; 16],
    pub negative_z: [u8; 16],
    pub luminance: f32,
    pub rotation: f32,
}

fn asset_bytes(id: AssetId) -> [u8; 16] {
    *id.value().as_bytes()
}

fn asset_id(bytes: [u8; 16]) -> AssetId {
    AssetId::from_uuid(Uuid::from_bytes(bytes))
}

impl From<&SkyCubemap> for FfiSkyCubemap {
    fn from(sky: &SkyCubemap) -> Self {
        Self {
            positive_x: asset_bytes(sky.positive_x().id()),
            negative_x: asset_bytes(sky.negative_x().id()),
            positive_y: asset_bytes(sky.positive_y().id()),
            negative_y: asset_bytes(sky.negative_y().id()),
            positive_z: asset_bytes(sky.positive_z().id()),
            negative_z: asset_bytes(sky.negative_z().id()),
            luminance: sky.luminance(),
            rotation: sky.rotation(),
        }
    }
}

impl TryFrom<FfiSkyCubemap> for SkyCubemap {
    type Error = InvalidSkyCubemap;

    /// The component `data` describes, checked the way a scene load checks it.
    fn try_from(data: FfiSkyCubemap) -> Result<Self, Self::Error> {
        Self::default()
            .with_positive_x(AssetRef::new(asset_id(data.positive_x)))
            .with_negative_x(AssetRef::new(asset_id(data.negative_x)))
            .with_positive_y(AssetRef::new(asset_id(data.positive_y)))
            .with_negative_y(AssetRef::new(asset_id(data.negative_y)))
            .with_positive_z(AssetRef::new(asset_id(data.positive_z)))
            .with_negative_z(AssetRef::new(asset_id(data.negative_z)))
            .with_luminance(data.luminance)?
            .with_rotation(data.rotation)
    }
}

/// Read the entity's [`Atmosphere`] into `out_data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_atmosphere_get(entity: FfiEntity, out_data: Out<'_, FfiAtmosphere>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_component(entity, out_data))
}

/// Replace the entity's [`Atmosphere`] with `data`, after checking it the
/// way a scene load does.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_atmosphere_set(entity: FfiEntity, data: In<'_, FfiAtmosphere>) -> StatusCode {
    acacia_ffi_abi::guard(|| set_component(entity, data, Atmosphere::try_from))
}

/// Read the entity's [`SkyCubemap`] into `out_data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_sky_cubemap_get(
    entity: FfiEntity,
    out_data: Out<'_, FfiSkyCubemap>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| get_component(entity, out_data))
}

/// Replace the entity's [`SkyCubemap`] with `data`, after checking it the
/// way a scene load does.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_sky_cubemap_set(entity: FfiEntity, data: In<'_, FfiSkyCubemap>) -> StatusCode {
    acacia_ffi_abi::guard(|| set_component(entity, data, SkyCubemap::try_from))
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "environment",
    exports: [
        acacia_environment_atmosphere_get,
        acacia_environment_atmosphere_set,
        acacia_environment_medium_earth,
        acacia_environment_atmosphere_medium,
        acacia_environment_rayleigh_phase,
        acacia_environment_mie_phase,
        acacia_environment_medium_thickness,
        acacia_environment_medium_rayleigh_density,
        acacia_environment_medium_mie_density,
        acacia_environment_medium_ozone_density,
        acacia_environment_medium_sample,
        acacia_environment_medium_ray_hits_ground,
        acacia_environment_medium_distance_to_top,
        acacia_environment_medium_distance_to_ground,
        acacia_environment_medium_optical_depth,
        acacia_environment_medium_transmittance,
        acacia_environment_medium_transmittance_to_top,
        acacia_environment_sky_cubemap_get,
        acacia_environment_sky_cubemap_set,
        acacia_environment_clouds_get,
        acacia_environment_clouds_set,
        acacia_environment_fog_get,
        acacia_environment_fog_set,
    ],
}

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
    retain_domain_ffi_exports();
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;
