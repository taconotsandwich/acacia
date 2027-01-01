use super::*;
use acacia_environment::engine::FogFields;
use acacia_environment::{InvalidVolumetricFog, VolumetricFog};

impl ScriptedComponent for FfiVolumetricFog {
    type Component = VolumetricFog;
    const OVERLAY: &'static str = "acacia.environment.VolumetricFog";
    const MISSING: &'static str = "entity does not have a VolumetricFog component";
}

/// ABI form of the scene's homogeneous fog medium.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiVolumetricFog {
    pub density: f32,
    pub scattering: f32,
    pub absorption: f32,
    pub anisotropy: f32,
}
impl From<&VolumetricFog> for FfiVolumetricFog {
    fn from(fog: &VolumetricFog) -> Self {
        Self {
            density: fog.density(),
            scattering: fog.scattering(),
            absorption: fog.absorption(),
            anisotropy: fog.anisotropy(),
        }
    }
}
impl TryFrom<FfiVolumetricFog> for VolumetricFog {
    type Error = InvalidVolumetricFog;

    /// The component `fog` describes, checked the way a scene load checks it.
    fn try_from(fog: FfiVolumetricFog) -> Result<Self, Self::Error> {
        FogFields {
            density: fog.density,
            scattering: fog.scattering,
            absorption: fog.absorption,
            anisotropy: fog.anisotropy,
        }
        .try_into()
    }
}

/// Read the entity's fog medium.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_fog_get(entity: FfiEntity, out_data: Out<'_, FfiVolumetricFog>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_component(entity, out_data))
}

/// Validate and atomically replace the entity's fog medium.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_environment_fog_set(entity: FfiEntity, data: In<'_, FfiVolumetricFog>) -> StatusCode {
    acacia_ffi_abi::guard(|| set_component(entity, data, VolumetricFog::try_from))
}
