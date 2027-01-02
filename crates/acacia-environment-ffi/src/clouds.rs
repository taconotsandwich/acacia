use super::*;
use acacia_core::Vector2;
use acacia_environment::engine::CloudFields;
use acacia_environment::{InvalidVolumetricClouds, VolumetricClouds};
use acacia_scripting_core::FfiVec2;

impl ScriptedComponent for FfiVolumetricClouds {
    type Component = VolumetricClouds;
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
    pub casts_shadows: u32,
}

impl From<&VolumetricClouds> for FfiVolumetricClouds {
    fn from(clouds: &VolumetricClouds) -> Self {
        Self {
            bottom_altitude: clouds.bottom_altitude(),
            thickness: clouds.thickness(),
            coverage: clouds.coverage(),
            cloud_type: clouds.cloud_type(),
            extinction: clouds.extinction(),
            scattering_albedo: clouds.scattering_albedo(),
            wind: FfiVec2 {
                x: clouds.wind().x,
                y: clouds.wind().y,
            },
            weather_map: asset_bytes(clouds.weather_map().id()),
            casts_shadows: u32::from(clouds.casts_shadows()),
        }
    }
}

impl TryFrom<FfiVolumetricClouds> for VolumetricClouds {
    type Error = InvalidVolumetricClouds;

    /// The component `data` describes, checked the way a scene load checks it.
    fn try_from(data: FfiVolumetricClouds) -> Result<Self, Self::Error> {
        CloudFields {
            bottom_altitude: data.bottom_altitude,
            thickness: data.thickness,
            coverage: data.coverage,
            cloud_type: data.cloud_type,
            extinction: data.extinction,
            scattering_albedo: data.scattering_albedo,
            wind: Vector2::new(data.wind.x, data.wind.y),
            weather_map: asset_id(data.weather_map),
            casts_shadows: data.casts_shadows != 0,
        }
        .try_into()
    }
}

/// Read the entity's cloud layer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_clouds_get(
    entity: FfiEntity,
    out_data: Out<'_, FfiVolumetricClouds>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| get_component(entity, out_data))
}

/// Validate and replace the entity's cloud layer atomically.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_clouds_set(entity: FfiEntity, data: In<'_, FfiVolumetricClouds>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        set_component(entity, data, |data: FfiVolumetricClouds| {
            if data.casts_shadows > 1 {
                return Err("VolumetricClouds casts_shadows must be zero or one".to_string());
            }
            VolumetricClouds::try_from(data).map_err(|invalid| invalid.to_string())
        })
    })
}
