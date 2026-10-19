//! FFI exports for the environment components this crate owns.
//!
//! A script reads and writes an [`Atmosphere`] whole, as one plain struct,
//! the way a light is edited: the fields are tuned together and only mean
//! something together. A write is validated before it touches the world, so
//! a rejected call leaves the component exactly as it was. Inside a deferred
//! script dispatch the write is queued for the end of the dispatch and
//! recorded in the script overlay, so the script reads back what it wrote.
//!
//! The descriptors these are generated from live beside them in
//! `api/environment.toml`, registered with acacia-bindgen through
//! `API_SOURCE_DIRS`. The table below is this crate's side of the
//! [`acacia_scripting_core::domain_ffi`] contract:
//! `tests/integration/main.rs` asserts it names every export this crate
//! declares.

use acacia_core::Entity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};
use glam::Vec3;

pub use crate::ffi_medium::*;
use crate::Atmosphere;

/// Script overlay key of a deferred [`Atmosphere`] write.
const ATMOSPHERE_OVERLAY: &str = "acacia.environment.Atmosphere";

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
    FfiVec3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}

pub(crate) fn vec3(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

impl From<&Atmosphere> for FfiAtmosphere {
    fn from(atmosphere: &Atmosphere) -> Self {
        Self {
            sea_level: atmosphere.sea_level,
            planet_radius: atmosphere.planet_radius,
            thickness: atmosphere.thickness,
            rayleigh: ffi_vec3(atmosphere.rayleigh),
            mie: ffi_vec3(atmosphere.mie),
            ozone: ffi_vec3(atmosphere.ozone),
            haze: atmosphere.haze,
            ground_albedo: ffi_vec3(atmosphere.ground_albedo),
        }
    }
}

impl From<FfiAtmosphere> for Atmosphere {
    fn from(data: FfiAtmosphere) -> Self {
        Self {
            sea_level: data.sea_level,
            planet_radius: data.planet_radius,
            thickness: data.thickness,
            rayleigh: vec3(data.rayleigh),
            mie: vec3(data.mie),
            ozone: vec3(data.ozone),
            haze: data.haze,
            ground_albedo: vec3(data.ground_albedo),
        }
    }
}

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn missing_atmosphere() -> StatusCode {
    set_last_error("entity does not have an Atmosphere component");
    StatusCode::ComponentNotFound
}

/// The atmosphere a script sees: its own deferred write if it made one this
/// dispatch, the component otherwise.
fn read_atmosphere(entity: Entity) -> Result<Atmosphere, StatusCode> {
    read_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        if let Some(pending) =
            script_commands::overlay_get_value::<Atmosphere>(entity, ATMOSPHERE_OVERLAY)
        {
            return Ok(pending);
        }
        world
            .get_component::<Atmosphere>(entity)
            .map(|atmosphere| atmosphere.clone())
            .ok_or_else(missing_atmosphere)
    })
    .unwrap_or_else(|| Err(no_world()))
}

fn write_atmosphere(entity: Entity, atmosphere: Atmosphere) -> StatusCode {
    if script_commands::is_deferred() {
        script_commands::overlay_record_value(entity, ATMOSPHERE_OVERLAY, atmosphere.clone());
        script_commands::push_world_command(move |world| {
            if let Some(component) = world.get_component_mut::<Atmosphere>(entity) {
                *component = atmosphere;
            }
        });
        return StatusCode::Ok;
    }
    write_world(
        |world| match world.get_component_mut::<Atmosphere>(entity) {
            Some(component) => {
                *component = atmosphere;
                StatusCode::Ok
            }
            None => missing_atmosphere(),
        },
    )
    .unwrap_or_else(no_world)
}

/// Read the entity's [`Atmosphere`] into `out_data`.
///
/// # Safety
///
/// `out_data` must be null or valid for a write of one [`FfiAtmosphere`].
#[no_mangle]
pub unsafe extern "C" fn acacia_environment_atmosphere_get(
    entity: FfiEntity,
    out_data: *mut FfiAtmosphere,
) -> StatusCode {
    if out_data.is_null() {
        set_last_error("out_data is null");
        return StatusCode::InvalidArgument;
    }
    match read_atmosphere(Entity::from(entity)) {
        Ok(atmosphere) => {
            // SAFETY: the caller guarantees a non-null `out_data` is valid
            // for one write.
            unsafe { out_data.write(FfiAtmosphere::from(&atmosphere)) };
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Replace the entity's [`Atmosphere`] with `data`, after checking it the
/// way a scene load does.
///
/// # Safety
///
/// `data` must be null or valid for a read of one [`FfiAtmosphere`].
#[no_mangle]
pub unsafe extern "C" fn acacia_environment_atmosphere_set(
    entity: FfiEntity,
    data: *const FfiAtmosphere,
) -> StatusCode {
    if data.is_null() {
        set_last_error("data is null");
        return StatusCode::InvalidArgument;
    }
    // SAFETY: the caller guarantees a non-null `data` is valid for one read.
    let atmosphere = Atmosphere::from(unsafe { data.read() });
    if let Err(invalid) = atmosphere.validate() {
        set_last_error(&invalid.to_string());
        return StatusCode::InvalidArgument;
    }
    let entity = Entity::from(entity);
    if let Err(status) = read_atmosphere(entity) {
        return status;
    }
    write_atmosphere(entity, atmosphere)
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
    ],
}
