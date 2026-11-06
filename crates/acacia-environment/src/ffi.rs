//! FFI exports for the environment components this crate owns.
//!
//! A script reads and writes an [`Atmosphere`] or a [`SkyCubemap`] whole,
//! as one plain struct, the way a light is edited: the fields are tuned
//! together and only mean something together. A write is validated before
//! it touches the world, so a rejected call leaves the component exactly as
//! it was. Inside a deferred script dispatch the write is queued for the end
//! of the dispatch and recorded in the script overlay, so the script reads
//! back what it wrote.
//!
//! The descriptors these are generated from live beside them in
//! `api/environment.toml`, registered with acacia-bindgen through
//! `API_SOURCE_DIRS`. The table below is this crate's side of the
//! [`acacia_scripting_core::domain_ffi`] contract:
//! `tests/integration/main.rs` asserts it names every export this crate
//! declares.

use acacia_core::{AssetId, Entity};
use acacia_ecs::Component;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};
use glam::Vec3;
use uuid::Uuid;

pub use crate::ffi_medium::*;
#[path = "ffi_clouds.rs"]
mod clouds;
use crate::{Atmosphere, SkyCubemap};
pub use clouds::*;
#[path = "ffi_fog.rs"]
mod fog;
pub use fog::*;

/// A component scripts read and write whole through this module.
trait ScriptedComponent: Component + Clone {
    /// Script overlay key of a deferred write.
    const OVERLAY: &'static str;
    /// The error a script gets for an entity without the component.
    const MISSING: &'static str;
}

impl ScriptedComponent for Atmosphere {
    const OVERLAY: &'static str = "acacia.environment.Atmosphere";
    const MISSING: &'static str = "entity does not have an Atmosphere component";
}

impl ScriptedComponent for SkyCubemap {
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
    *id.uuid().as_bytes()
}

fn asset_id(bytes: [u8; 16]) -> AssetId {
    AssetId::from_uuid(Uuid::from_bytes(bytes))
}

impl From<&SkyCubemap> for FfiSkyCubemap {
    fn from(sky: &SkyCubemap) -> Self {
        Self {
            positive_x: asset_bytes(sky.positive_x),
            negative_x: asset_bytes(sky.negative_x),
            positive_y: asset_bytes(sky.positive_y),
            negative_y: asset_bytes(sky.negative_y),
            positive_z: asset_bytes(sky.positive_z),
            negative_z: asset_bytes(sky.negative_z),
            luminance: sky.luminance,
            rotation: sky.rotation,
        }
    }
}

impl From<FfiSkyCubemap> for SkyCubemap {
    fn from(data: FfiSkyCubemap) -> Self {
        Self {
            positive_x: asset_id(data.positive_x),
            negative_x: asset_id(data.negative_x),
            positive_y: asset_id(data.positive_y),
            negative_y: asset_id(data.negative_y),
            positive_z: asset_id(data.positive_z),
            negative_z: asset_id(data.negative_z),
            luminance: data.luminance,
            rotation: data.rotation,
        }
    }
}

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn missing<C: ScriptedComponent>() -> StatusCode {
    set_last_error(C::MISSING);
    StatusCode::ComponentNotFound
}

/// The component a script sees: its own deferred write if it made one this
/// dispatch, the component otherwise.
fn read_component<C: ScriptedComponent>(entity: Entity) -> Result<C, StatusCode> {
    read_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        if let Some(pending) = script_commands::overlay_get_value::<C>(entity, C::OVERLAY) {
            return Ok(pending);
        }
        world
            .get_component::<C>(entity)
            .map(|component| component.clone())
            .ok_or_else(missing::<C>)
    })
    .unwrap_or_else(|| Err(no_world()))
}

fn write_component<C: ScriptedComponent>(entity: Entity, value: C) -> StatusCode {
    if script_commands::is_deferred() {
        script_commands::overlay_record_value(entity, C::OVERLAY, value.clone());
        script_commands::push_world_command(move |world| {
            if let Some(component) = world.get_component_mut::<C>(entity) {
                *component = value;
            }
        });
        return StatusCode::Ok;
    }
    write_world(|world| match world.get_component_mut::<C>(entity) {
        Some(component) => {
            *component = value;
            StatusCode::Ok
        }
        None => missing::<C>(),
    })
    .unwrap_or_else(no_world)
}

/// Read the entity's component into a non-null `out_data`, or refuse a
/// null one.
///
/// # Safety
///
/// `out_data` must be null or valid for a write of one `F`.
unsafe fn get_component<C: ScriptedComponent, F: for<'a> From<&'a C>>(
    entity: FfiEntity,
    out_data: *mut F,
) -> StatusCode {
    if out_data.is_null() {
        set_last_error("out_data is null");
        return StatusCode::InvalidArgument;
    }
    match read_component::<C>(Entity::from(entity)) {
        Ok(component) => {
            // SAFETY: the caller guarantees a non-null `out_data` is valid
            // for one write.
            unsafe { out_data.write(F::from(&component)) };
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Replace the entity's component with the one `data` describes once
/// `validate` accepts it, so a rejected call leaves the world untouched.
///
/// # Safety
///
/// `data` must be null or valid for a read of one `F`.
unsafe fn set_component<C, F, E>(
    entity: FfiEntity,
    data: *const F,
    validate: impl FnOnce(&C) -> Result<(), E>,
) -> StatusCode
where
    C: ScriptedComponent + From<F>,
    E: std::fmt::Display,
{
    if data.is_null() {
        set_last_error("data is null");
        return StatusCode::InvalidArgument;
    }
    // SAFETY: the caller guarantees a non-null `data` is valid for one read.
    let component = C::from(unsafe { data.read() });
    if let Err(invalid) = validate(&component) {
        set_last_error(&invalid.to_string());
        return StatusCode::InvalidArgument;
    }
    let entity = Entity::from(entity);
    if let Err(status) = read_component::<C>(entity) {
        return status;
    }
    write_component(entity, component)
}

/// Read the entity's [`Atmosphere`] into `out_data`.
///
/// # Safety
///
/// `out_data` must be null or valid for a write of one [`FfiAtmosphere`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_atmosphere_get(
    entity: FfiEntity,
    out_data: *mut FfiAtmosphere,
) -> StatusCode {
    // SAFETY: forwarded from this function's contract.
    unsafe { get_component::<Atmosphere, _>(entity, out_data) }
}

/// Replace the entity's [`Atmosphere`] with `data`, after checking it the
/// way a scene load does.
///
/// # Safety
///
/// `data` must be null or valid for a read of one [`FfiAtmosphere`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_atmosphere_set(
    entity: FfiEntity,
    data: *const FfiAtmosphere,
) -> StatusCode {
    // SAFETY: forwarded from this function's contract.
    unsafe { set_component(entity, data, Atmosphere::validate) }
}

/// Read the entity's [`SkyCubemap`] into `out_data`.
///
/// # Safety
///
/// `out_data` must be null or valid for a write of one [`FfiSkyCubemap`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_sky_cubemap_get(
    entity: FfiEntity,
    out_data: *mut FfiSkyCubemap,
) -> StatusCode {
    // SAFETY: forwarded from this function's contract.
    unsafe { get_component::<SkyCubemap, _>(entity, out_data) }
}

/// Replace the entity's [`SkyCubemap`] with `data`, after checking it the
/// way a scene load does.
///
/// # Safety
///
/// `data` must be null or valid for a read of one [`FfiSkyCubemap`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_sky_cubemap_set(
    entity: FfiEntity,
    data: *const FfiSkyCubemap,
) -> StatusCode {
    // SAFETY: forwarded from this function's contract.
    unsafe { set_component(entity, data, SkyCubemap::validate) }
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
