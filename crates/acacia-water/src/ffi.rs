//! FFI exports for the water components this crate owns.
//!
//! A script reads and writes a [`WaterSurface`] or a [`Buoyancy`] whole,
//! as one plain struct: the fields are tuned together and only mean
//! something together. A write is validated before it touches the world, so
//! a rejected call leaves the component exactly as it was. Inside a deferred
//! script dispatch the write is queued for the end of the dispatch and
//! recorded in the script overlay, so the script reads back what it wrote.
//!
//! Sampling reads the [`crate::WaterSurfaces`] the last fixed step left, so a
//! surface a script edits moves the water from the next fixed step on.
//!
//! The descriptors these are generated from live beside them in
//! `api/water.toml`, registered with acacia-bindgen through
//! `API_SOURCE_DIRS`. The table below is this crate's side of the
//! [`acacia_scripting_core::domain_ffi`] contract.

use acacia_core::Entity;
use acacia_ecs::Component;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, FfiVec2, FfiVec3, StatusCode};
use glam::{Vec2, Vec3};

use crate::{Buoyancy, Water, WaterKind, WaterSample, WaterSurface};

/// A component scripts read and write whole through this module.
trait ScriptedComponent: Component + Clone {
    /// Script overlay key of a deferred write.
    const OVERLAY: &'static str;
    /// The error a script gets for an entity without the component.
    const MISSING: &'static str;
}

impl ScriptedComponent for WaterSurface {
    const OVERLAY: &'static str = "acacia.water.WaterSurface";
    const MISSING: &'static str = "entity does not have a WaterSurface component";
}

impl ScriptedComponent for Buoyancy {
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

/// Write the entity's `C` to `out_data` in its FFI form `F`.
///
/// # Safety
///
/// `out_data` must be null or valid for a write of one `F`.
unsafe fn get_component<C, F>(entity: FfiEntity, out_data: *mut F) -> StatusCode
where
    C: ScriptedComponent,
    F: for<'a> From<&'a C> + Copy,
{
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

/// Replace the entity's `C` with the one `data` describes, after checking
/// it the way a scene load does.
///
/// # Safety
///
/// `data` must be null or valid for a read of one `F`.
unsafe fn set_component<C, F>(entity: FfiEntity, data: *const F) -> StatusCode
where
    C: ScriptedComponent + TryFrom<F, Error = String>,
    F: Copy,
{
    if data.is_null() {
        set_last_error("data is null");
        return StatusCode::InvalidArgument;
    }
    // SAFETY: the caller guarantees a non-null `data` is valid for one read.
    let value = match C::try_from(unsafe { data.read() }) {
        Ok(value) => value,
        Err(invalid) => {
            set_last_error(&invalid);
            return StatusCode::InvalidArgument;
        }
    };
    let entity = Entity::from(entity);
    if let Err(status) = read_component::<C>(entity) {
        return status;
    }
    write_component(entity, value)
}

/// Read the entity's [`WaterSurface`] into `out_data`.
///
/// # Safety
///
/// `out_data` must be null or valid for a write of one
/// [`FfiWaterSurface`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_water_surface_get(
    entity: FfiEntity,
    out_data: *mut FfiWaterSurface,
) -> StatusCode {
    // SAFETY: forwarded from this function's contract.
    unsafe { get_component::<WaterSurface, _>(entity, out_data) }
}

/// Replace the entity's [`WaterSurface`] with `data`, after checking it
/// the way a scene load does.
///
/// # Safety
///
/// `data` must be null or valid for a read of one [`FfiWaterSurface`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_water_surface_set(
    entity: FfiEntity,
    data: *const FfiWaterSurface,
) -> StatusCode {
    // SAFETY: forwarded from this function's contract.
    unsafe { set_component::<WaterSurface, _>(entity, data) }
}

/// Read the entity's [`Buoyancy`] into `out_data`.
///
/// # Safety
///
/// `out_data` must be null or valid for a write of one [`FfiBuoyancy`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_water_buoyancy_get(
    entity: FfiEntity,
    out_data: *mut FfiBuoyancy,
) -> StatusCode {
    // SAFETY: forwarded from this function's contract.
    unsafe { get_component::<Buoyancy, _>(entity, out_data) }
}

/// Replace the entity's [`Buoyancy`] with `data`, after checking it the
/// way a scene load does.
///
/// # Safety
///
/// `data` must be null or valid for a read of one [`FfiBuoyancy`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_water_buoyancy_set(
    entity: FfiEntity,
    data: *const FfiBuoyancy,
) -> StatusCode {
    // SAFETY: forwarded from this function's contract.
    unsafe { set_component::<Buoyancy, _>(entity, data) }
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
#[unsafe(no_mangle)]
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
        acacia_water_buoyancy_get,
        acacia_water_buoyancy_set,
        acacia_water_sample,
    ],
}
