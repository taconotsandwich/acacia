//! FFI exports for the water surfaces this crate owns.
//!
//! A script reads and writes a [`WaterSurface`] whole, as one plain
//! struct: its fields are tuned together and only mean something together.
//! A write is validated before it touches the world, so a rejected call
//! leaves the component exactly as it was. Inside a deferred script dispatch
//! the write is queued for the end of the dispatch and recorded in the
//! script overlay, so the script reads back what it wrote.
//!
//! Sampling reads the [`crate::WaterSurfaces`] the last fixed step left, so a
//! surface a script edits moves the water from the next fixed step on.
//!
//! The descriptors these are generated from live beside them in
//! `api/water.toml`, registered with acacia-bindgen through
//! `API_SOURCE_DIRS`. The table below is this crate's side of the
//! [`acacia_scripting_core::domain_ffi`] contract.

use acacia_core::Entity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, FfiVec2, FfiVec3, StatusCode};
use glam::{Vec2, Vec3};

use crate::{Water, WaterKind, WaterSample, WaterSurface};

/// Script overlay key of a deferred [`WaterSurface`] write.
const SURFACE_OVERLAY: &str = "acacia.water.WaterSurface";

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
    FfiVec3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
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

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn missing_surface() -> StatusCode {
    set_last_error("entity does not have a WaterSurface component");
    StatusCode::ComponentNotFound
}

/// The surface a script sees: its own deferred write if it made one this
/// dispatch, the component otherwise.
fn read_surface(entity: Entity) -> Result<WaterSurface, StatusCode> {
    read_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        if let Some(pending) =
            script_commands::overlay_get_value::<WaterSurface>(entity, SURFACE_OVERLAY)
        {
            return Ok(pending);
        }
        world
            .get_component::<WaterSurface>(entity)
            .map(|surface| surface.clone())
            .ok_or_else(missing_surface)
    })
    .unwrap_or_else(|| Err(no_world()))
}

fn write_surface(entity: Entity, surface: WaterSurface) -> StatusCode {
    if script_commands::is_deferred() {
        script_commands::overlay_record_value(entity, SURFACE_OVERLAY, surface.clone());
        script_commands::push_world_command(move |world| {
            if let Some(component) = world.get_component_mut::<WaterSurface>(entity) {
                *component = surface;
            }
        });
        return StatusCode::Ok;
    }
    write_world(
        |world| match world.get_component_mut::<WaterSurface>(entity) {
            Some(component) => {
                *component = surface;
                StatusCode::Ok
            }
            None => missing_surface(),
        },
    )
    .unwrap_or_else(no_world)
}

/// Read the entity's [`WaterSurface`] into `out_data`.
///
/// # Safety
///
/// `out_data` must be null or valid for a write of one
/// [`FfiWaterSurface`].
#[no_mangle]
pub unsafe extern "C" fn acacia_water_surface_get(
    entity: FfiEntity,
    out_data: *mut FfiWaterSurface,
) -> StatusCode {
    if out_data.is_null() {
        set_last_error("out_data is null");
        return StatusCode::InvalidArgument;
    }
    match read_surface(Entity::from(entity)) {
        Ok(surface) => {
            // SAFETY: the caller guarantees a non-null `out_data` is valid
            // for one write.
            unsafe { out_data.write(FfiWaterSurface::from(&surface)) };
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Replace the entity's [`WaterSurface`] with `data`, after checking it
/// the way a scene load does.
///
/// # Safety
///
/// `data` must be null or valid for a read of one [`FfiWaterSurface`].
#[no_mangle]
pub unsafe extern "C" fn acacia_water_surface_set(
    entity: FfiEntity,
    data: *const FfiWaterSurface,
) -> StatusCode {
    if data.is_null() {
        set_last_error("data is null");
        return StatusCode::InvalidArgument;
    }
    // SAFETY: the caller guarantees a non-null `data` is valid for one read.
    let surface = match WaterSurface::try_from(unsafe { data.read() }) {
        Ok(surface) => surface,
        Err(invalid) => {
            set_last_error(&invalid);
            return StatusCode::InvalidArgument;
        }
    };
    let entity = Entity::from(entity);
    if let Err(status) = read_surface(entity) {
        return status;
    }
    write_surface(entity, surface)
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
#[no_mangle]
pub unsafe extern "C" fn acacia_water_sample(
    positions: *const FfiVec3,
    out_samples: *mut FfiWaterSample,
    out_found: *mut u8,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if positions.is_null() || out_samples.is_null() || out_found.is_null() {
        set_last_error("a sample buffer is null");
        return StatusCode::InvalidArgument;
    }
    // SAFETY: positions holds count initialized, readable elements.
    let positions = unsafe { std::slice::from_raw_parts(positions, count) };
    read_world(|world| {
        for (index, position) in positions.iter().enumerate() {
            let hit = Water::try_sample(world, vec3(*position));
            // SAFETY: each non-overlapping output buffer has count writable
            // slots. Pointer writes also accept uninitialized output storage.
            unsafe {
                out_found.add(index).write(u8::from(hit.is_some()));
                if let Some(hit) = hit {
                    out_samples.add(index).write(FfiWaterSample::from(hit));
                }
            }
        }
        StatusCode::Ok
    })
    .unwrap_or_else(no_world)
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "water",
    exports: [
        acacia_water_surface_get,
        acacia_water_surface_set,
        acacia_water_sample,
    ],
}
