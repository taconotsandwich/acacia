use super::*;
use crate::VolumetricClouds;
use acacia_scripting_core::FfiVec2;

impl ScriptedComponent for VolumetricClouds {
    const OVERLAY: &'static str = "acacia.environment.VolumetricClouds";
    const MISSING: &'static str = "entity does not have a VolumetricClouds component";
}

/// The ABI form of the cloud layer. The shadow flag is exactly zero or one.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiVolumetricClouds {
    pub bottom_altitude: f32,
    pub thickness: f32,
    pub coverage: f32,
    pub cloud_type: f32,
    pub extinction: f32,
    pub scattering_albedo: f32,
    pub wind: FfiVec2,
    pub weather_map: [u8; 16],
    pub cast_shadows: u32,
}

impl From<&VolumetricClouds> for FfiVolumetricClouds {
    fn from(clouds: &VolumetricClouds) -> Self {
        Self {
            bottom_altitude: clouds.bottom_altitude,
            thickness: clouds.thickness,
            coverage: clouds.coverage,
            cloud_type: clouds.cloud_type,
            extinction: clouds.extinction,
            scattering_albedo: clouds.scattering_albedo,
            wind: FfiVec2 {
                x: clouds.wind.x,
                y: clouds.wind.y,
            },
            weather_map: asset_bytes(clouds.weather_map),
            cast_shadows: u32::from(clouds.cast_shadows),
        }
    }
}

impl From<FfiVolumetricClouds> for VolumetricClouds {
    fn from(data: FfiVolumetricClouds) -> Self {
        Self {
            bottom_altitude: data.bottom_altitude,
            thickness: data.thickness,
            coverage: data.coverage,
            cloud_type: data.cloud_type,
            extinction: data.extinction,
            scattering_albedo: data.scattering_albedo,
            wind: glam::Vec2::new(data.wind.x, data.wind.y),
            weather_map: asset_id(data.weather_map),
            cast_shadows: data.cast_shadows != 0,
        }
    }
}

/// Read the entity's cloud layer.
///
/// # Safety
/// `out_data` must be null or valid for a write of one cloud struct.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_clouds_get(
    entity: FfiEntity,
    out_data: *mut FfiVolumetricClouds,
) -> StatusCode {
    // SAFETY: forwarded from the caller's contract.
    unsafe { get_component::<VolumetricClouds, _>(entity, out_data) }
}

/// Validate and replace the entity's cloud layer atomically.
///
/// # Safety
/// `data` must be null or valid for a read of one cloud struct.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_clouds_set(
    entity: FfiEntity,
    data: *const FfiVolumetricClouds,
) -> StatusCode {
    // SAFETY: a non-null pointer is readable under the caller's contract.
    if !data.is_null() && unsafe { (*data).cast_shadows } > 1 {
        set_last_error("VolumetricClouds cast_shadows must be zero or one");
        return StatusCode::InvalidArgument;
    }
    // SAFETY: forwarded from the caller's contract.
    unsafe { set_component(entity, data, VolumetricClouds::validate) }
}
