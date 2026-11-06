use super::*;
use crate::VolumetricFog;

impl ScriptedComponent for VolumetricFog {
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
            density: fog.density,
            scattering: fog.scattering,
            absorption: fog.absorption,
            anisotropy: fog.anisotropy,
        }
    }
}
impl From<FfiVolumetricFog> for VolumetricFog {
    fn from(fog: FfiVolumetricFog) -> Self {
        Self {
            density: fog.density,
            scattering: fog.scattering,
            absorption: fog.absorption,
            anisotropy: fog.anisotropy,
        }
    }
}

/// Read the entity's fog medium.
/// # Safety
/// `out_data` must be null or writable for one fog struct.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_fog_get(
    entity: FfiEntity,
    out_data: *mut FfiVolumetricFog,
) -> StatusCode {
    // SAFETY: forwarded from the caller's contract.
    unsafe { get_component::<VolumetricFog, _>(entity, out_data) }
}

/// Validate and atomically replace the entity's fog medium.
/// # Safety
/// `data` must be null or readable for one fog struct.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_environment_fog_set(
    entity: FfiEntity,
    data: *const FfiVolumetricFog,
) -> StatusCode {
    // SAFETY: forwarded from the caller's contract.
    unsafe { set_component(entity, data, VolumetricFog::validate) }
}
