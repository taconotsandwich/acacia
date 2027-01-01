use acacia_core::engine::{ToGlam, ToScript};
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiVec3, StatusCode, report};

use acacia_environment::{Atmosphere, AtmosphereMedium, MediumSample, mie_phase, rayleigh_phase};

use crate::{FfiAtmosphere, ffi_vec3, vec3};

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
            rayleigh_scattering: ffi_vec3(value.rayleigh_scattering.to_glam()),
            rayleigh_scale_height: value.rayleigh_scale_height,
            mie_scattering: ffi_vec3(value.mie_scattering.to_glam()),
            mie_absorption: ffi_vec3(value.mie_absorption.to_glam()),
            mie_scale_height: value.mie_scale_height,
            mie_anisotropy: value.mie_anisotropy,
            ozone_absorption: ffi_vec3(value.ozone_absorption.to_glam()),
            ozone_peak_altitude: value.ozone_peak_altitude,
            ozone_width: value.ozone_width,
            ground_albedo: ffi_vec3(value.ground_albedo.to_glam()),
        }
    }
}

impl From<FfiAtmosphereMedium> for AtmosphereMedium {
    fn from(value: FfiAtmosphereMedium) -> Self {
        Self::EARTH
            .with_bottom_radius(value.bottom_radius)
            .with_top_radius(value.top_radius)
            .with_rayleigh_scattering(vec3(value.rayleigh_scattering).to_script())
            .with_rayleigh_scale_height(value.rayleigh_scale_height)
            .with_mie_scattering(vec3(value.mie_scattering).to_script())
            .with_mie_absorption(vec3(value.mie_absorption).to_script())
            .with_mie_scale_height(value.mie_scale_height)
            .with_mie_anisotropy(value.mie_anisotropy)
            .with_ozone_absorption(vec3(value.ozone_absorption).to_script())
            .with_ozone_peak_altitude(value.ozone_peak_altitude)
            .with_ozone_width(value.ozone_width)
            .with_ground_albedo(vec3(value.ground_albedo).to_script())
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
            rayleigh_scattering: ffi_vec3(value.rayleigh_scattering.to_glam()),
            mie_scattering: ffi_vec3(value.mie_scattering.to_glam()),
            extinction: ffi_vec3(value.extinction.to_glam()),
        }
    }
}

fn query<T>(
    data: In<'_, FfiAtmosphereMedium>,
    out: Out<'_, T>,
    evaluate: impl FnOnce(AtmosphereMedium) -> T,
) -> StatusCode {
    let data = match required(data) {
        Ok(data) => *data,
        Err(err) => return report("data", err),
    };
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    let medium = AtmosphereMedium::from(data);
    if !medium.bottom_radius.is_finite()
        || !medium.top_radius.is_finite()
        || medium.bottom_radius <= 0.0
        || medium.top_radius <= medium.bottom_radius
        || !(medium.top_radius * medium.top_radius).is_finite()
    {
        set_last_error("medium radii must define finite, positive ray geometry");
        return StatusCode::InvalidArgument;
    }
    out.write(evaluate(medium));
    StatusCode::Ok
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_medium_earth(out: Out<'_, FfiAtmosphereMedium>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        out.write(AtmosphereMedium::EARTH.into());
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_atmosphere_medium(
    data: In<'_, FfiAtmosphere>,
    out: Out<'_, FfiAtmosphereMedium>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let atmosphere = match Atmosphere::try_from(data) {
            Ok(atmosphere) => atmosphere,
            Err(error) => {
                set_last_error(&error.to_string());
                return StatusCode::InvalidArgument;
            }
        };
        out.write(atmosphere.medium().into());
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_rayleigh_phase(cos_theta: f32) -> f32 {
    acacia_ffi_abi::guard(|| rayleigh_phase(cos_theta))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_mie_phase(cos_theta: f32, g: f32) -> f32 {
    acacia_ffi_abi::guard(|| mie_phase(cos_theta, g))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_medium_thickness(
    data: In<'_, FfiAtmosphereMedium>,
    out: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| query(data, out, |medium| medium.thickness()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_medium_rayleigh_density(
    data: In<'_, FfiAtmosphereMedium>,
    altitude: f32,
    out: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| query(data, out, |medium| medium.rayleigh_density(altitude)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_medium_mie_density(
    data: In<'_, FfiAtmosphereMedium>,
    altitude: f32,
    out: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| query(data, out, |medium| medium.mie_density(altitude)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_medium_ozone_density(
    data: In<'_, FfiAtmosphereMedium>,
    altitude: f32,
    out: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| query(data, out, |medium| medium.ozone_density(altitude)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_medium_sample(
    data: In<'_, FfiAtmosphereMedium>,
    altitude: f32,
    out: Out<'_, FfiMediumSample>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| query(data, out, |medium| FfiMediumSample::from(medium.sample(altitude))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_medium_ray_hits_ground(
    data: In<'_, FfiAtmosphereMedium>,
    r: f32,
    mu: f32,
    out: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| query(data, out, |medium| u8::from(medium.ray_hits_ground(r, mu))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_medium_distance_to_top(
    data: In<'_, FfiAtmosphereMedium>,
    r: f32,
    mu: f32,
    out: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| query(data, out, |medium| medium.distance_to_top(r, mu)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_medium_distance_to_ground(
    data: In<'_, FfiAtmosphereMedium>,
    r: f32,
    mu: f32,
    out: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| query(data, out, |medium| medium.distance_to_ground(r, mu)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_medium_optical_depth(
    data: In<'_, FfiAtmosphereMedium>,
    r: f32,
    mu: f32,
    distance: f32,
    out: Out<'_, FfiVec3>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        query(data, out, |medium| {
            ffi_vec3(medium.optical_depth(r, mu, distance).to_glam())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_medium_transmittance(
    data: In<'_, FfiAtmosphereMedium>,
    r: f32,
    mu: f32,
    distance: f32,
    out: Out<'_, FfiVec3>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        query(data, out, |medium| {
            ffi_vec3(medium.transmittance(r, mu, distance).to_glam())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_medium_transmittance_to_top(
    data: In<'_, FfiAtmosphereMedium>,
    r: f32,
    mu: f32,
    out: Out<'_, FfiVec3>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        query(data, out, |medium| {
            ffi_vec3(medium.transmittance_to_top(r, mu).to_glam())
        })
    })
}
