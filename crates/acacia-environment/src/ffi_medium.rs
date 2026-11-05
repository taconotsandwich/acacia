use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiVec3, StatusCode};

use crate::ffi::{FfiAtmosphere, ffi_vec3, vec3};
use crate::{Atmosphere, AtmosphereMedium, MediumSample, mie_phase, rayleigh_phase};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiAtmosphereMedium {
    pub bottom_radius: f32,
    pub top_radius: f32,
    pub rayleigh_scattering: FfiVec3,
    pub rayleigh_scale_height: f32,
    pub mie_scattering: FfiVec3,
    pub mie_absorption: FfiVec3,
    pub mie_scale_height: f32,
    pub mie_anisotropy: f32,
    pub ozone_absorption: FfiVec3,
    pub ozone_peak_altitude: f32,
    pub ozone_width: f32,
    pub ground_albedo: FfiVec3,
}

impl From<AtmosphereMedium> for FfiAtmosphereMedium {
    fn from(value: AtmosphereMedium) -> Self {
        Self {
            bottom_radius: value.bottom_radius,
            top_radius: value.top_radius,
            rayleigh_scattering: ffi_vec3(value.rayleigh_scattering),
            rayleigh_scale_height: value.rayleigh_scale_height,
            mie_scattering: ffi_vec3(value.mie_scattering),
            mie_absorption: ffi_vec3(value.mie_absorption),
            mie_scale_height: value.mie_scale_height,
            mie_anisotropy: value.mie_anisotropy,
            ozone_absorption: ffi_vec3(value.ozone_absorption),
            ozone_peak_altitude: value.ozone_peak_altitude,
            ozone_width: value.ozone_width,
            ground_albedo: ffi_vec3(value.ground_albedo),
        }
    }
}

impl From<FfiAtmosphereMedium> for AtmosphereMedium {
    fn from(value: FfiAtmosphereMedium) -> Self {
        Self {
            bottom_radius: value.bottom_radius,
            top_radius: value.top_radius,
            rayleigh_scattering: vec3(value.rayleigh_scattering),
            rayleigh_scale_height: value.rayleigh_scale_height,
            mie_scattering: vec3(value.mie_scattering),
            mie_absorption: vec3(value.mie_absorption),
            mie_scale_height: value.mie_scale_height,
            mie_anisotropy: value.mie_anisotropy,
            ozone_absorption: vec3(value.ozone_absorption),
            ozone_peak_altitude: value.ozone_peak_altitude,
            ozone_width: value.ozone_width,
            ground_albedo: vec3(value.ground_albedo),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiMediumSample {
    pub rayleigh_scattering: FfiVec3,
    pub mie_scattering: FfiVec3,
    pub extinction: FfiVec3,
}

impl From<MediumSample> for FfiMediumSample {
    fn from(value: MediumSample) -> Self {
        Self {
            rayleigh_scattering: ffi_vec3(value.rayleigh_scattering),
            mie_scattering: ffi_vec3(value.mie_scattering),
            extinction: ffi_vec3(value.extinction),
        }
    }
}

unsafe fn query<T>(
    data: *const FfiAtmosphereMedium,
    out: *mut T,
    evaluate: impl FnOnce(AtmosphereMedium) -> T,
) -> StatusCode {
    if data.is_null() || out.is_null() {
        set_last_error("atmosphere query pointer is null");
        return StatusCode::InvalidArgument;
    }
    // SAFETY: each export requires valid non-null input and output pointers.
    let medium = AtmosphereMedium::from(unsafe { data.read() });
    if !medium.bottom_radius.is_finite()
        || !medium.top_radius.is_finite()
        || medium.bottom_radius <= 0.0
        || medium.top_radius <= medium.bottom_radius
        || !(medium.top_radius * medium.top_radius).is_finite()
    {
        set_last_error("medium radii must define finite, positive ray geometry");
        return StatusCode::InvalidArgument;
    }
    unsafe { out.write(evaluate(medium)) };
    StatusCode::Ok
}

/// # Safety
/// `out` must be null or writable for one medium.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_medium_earth(
    out: *mut FfiAtmosphereMedium,
) -> StatusCode {
    if out.is_null() {
        set_last_error("medium output pointer is null");
        return StatusCode::InvalidArgument;
    }
    // SAFETY: the caller guarantees one writable medium.
    unsafe { out.write(AtmosphereMedium::EARTH.into()) };
    StatusCode::Ok
}

/// # Safety
/// Non-null `data` and `out` must be valid for one read and write respectively.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_atmosphere_medium(
    data: *const FfiAtmosphere,
    out: *mut FfiAtmosphereMedium,
) -> StatusCode {
    if data.is_null() || out.is_null() {
        set_last_error("atmosphere query pointer is null");
        return StatusCode::InvalidArgument;
    }
    // SAFETY: the caller guarantees one readable atmosphere.
    let atmosphere = Atmosphere::from(unsafe { data.read() });
    if let Err(error) = atmosphere.validate() {
        set_last_error(&error.to_string());
        return StatusCode::InvalidArgument;
    }
    // SAFETY: the caller guarantees one writable medium.
    unsafe { out.write(atmosphere.medium().into()) };
    StatusCode::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_rayleigh_phase(cos_theta: f32) -> f32 {
    rayleigh_phase(cos_theta)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_mie_phase(cos_theta: f32, g: f32) -> f32 {
    mie_phase(cos_theta, g)
}

/// # Safety
/// Non-null pointers must be valid for one input read and output write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_medium_thickness(
    data: *const FfiAtmosphereMedium,
    out: *mut f32,
) -> StatusCode {
    // SAFETY: the caller guarantees valid input and output pointers.
    unsafe { query(data, out, |medium| medium.thickness()) }
}

/// # Safety
/// Non-null pointers must be valid for one input read and output write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_medium_rayleigh_density(
    data: *const FfiAtmosphereMedium,
    altitude: f32,
    out: *mut f32,
) -> StatusCode {
    // SAFETY: the caller guarantees valid input and output pointers.
    unsafe { query(data, out, |medium| medium.rayleigh_density(altitude)) }
}

/// # Safety
/// Non-null pointers must be valid for one input read and output write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_medium_mie_density(
    data: *const FfiAtmosphereMedium,
    altitude: f32,
    out: *mut f32,
) -> StatusCode {
    // SAFETY: the caller guarantees valid input and output pointers.
    unsafe { query(data, out, |medium| medium.mie_density(altitude)) }
}

/// # Safety
/// Non-null pointers must be valid for one input read and output write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_medium_ozone_density(
    data: *const FfiAtmosphereMedium,
    altitude: f32,
    out: *mut f32,
) -> StatusCode {
    // SAFETY: the caller guarantees valid input and output pointers.
    unsafe { query(data, out, |medium| medium.ozone_density(altitude)) }
}

/// # Safety
/// Non-null pointers must be valid for one input read and output write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_medium_sample(
    data: *const FfiAtmosphereMedium,
    altitude: f32,
    out: *mut FfiMediumSample,
) -> StatusCode {
    // SAFETY: the caller guarantees valid input and output pointers.
    unsafe {
        query(data, out, |medium| {
            FfiMediumSample::from(medium.sample(altitude))
        })
    }
}

/// # Safety
/// Non-null pointers must be valid for one input read and output write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_medium_ray_hits_ground(
    data: *const FfiAtmosphereMedium,
    r: f32,
    mu: f32,
    out: *mut u8,
) -> StatusCode {
    // SAFETY: the caller guarantees valid input and output pointers.
    unsafe { query(data, out, |medium| u8::from(medium.ray_hits_ground(r, mu))) }
}

/// # Safety
/// Non-null pointers must be valid for one input read and output write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_medium_distance_to_top(
    data: *const FfiAtmosphereMedium,
    r: f32,
    mu: f32,
    out: *mut f32,
) -> StatusCode {
    // SAFETY: the caller guarantees valid input and output pointers.
    unsafe { query(data, out, |medium| medium.distance_to_top(r, mu)) }
}

/// # Safety
/// Non-null pointers must be valid for one input read and output write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_medium_distance_to_ground(
    data: *const FfiAtmosphereMedium,
    r: f32,
    mu: f32,
    out: *mut f32,
) -> StatusCode {
    // SAFETY: the caller guarantees valid input and output pointers.
    unsafe { query(data, out, |medium| medium.distance_to_ground(r, mu)) }
}

/// # Safety
/// Non-null pointers must be valid for one input read and output write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_medium_optical_depth(
    data: *const FfiAtmosphereMedium,
    r: f32,
    mu: f32,
    distance: f32,
    out: *mut FfiVec3,
) -> StatusCode {
    // SAFETY: the caller guarantees valid input and output pointers.
    unsafe {
        query(data, out, |medium| {
            ffi_vec3(medium.optical_depth(r, mu, distance))
        })
    }
}

/// # Safety
/// Non-null pointers must be valid for one input read and output write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_medium_transmittance(
    data: *const FfiAtmosphereMedium,
    r: f32,
    mu: f32,
    distance: f32,
    out: *mut FfiVec3,
) -> StatusCode {
    // SAFETY: the caller guarantees valid input and output pointers.
    unsafe {
        query(data, out, |medium| {
            ffi_vec3(medium.transmittance(r, mu, distance))
        })
    }
}

/// # Safety
/// Non-null pointers must be valid for one input read and output write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_medium_transmittance_to_top(
    data: *const FfiAtmosphereMedium,
    r: f32,
    mu: f32,
    out: *mut FfiVec3,
) -> StatusCode {
    // SAFETY: the caller guarantees valid input and output pointers.
    unsafe {
        query(data, out, |medium| {
            ffi_vec3(medium.transmittance_to_top(r, mu))
        })
    }
}
