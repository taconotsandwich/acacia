//! The light of the sky the scene is lit by, as its probe at infinity.

use acacia_ecs::Resource;
use acacia_gpu::api::Buffer;

use crate::IblPrefilteredEnv;

/// The coefficients the sky's irradiance is held in: L2 spherical
/// harmonics, three bands.
pub const ENVIRONMENT_SH_COEFFICIENTS: usize = 9;

/// The light of the sky the scene is lit by, as its probe at infinity: the
/// captured sky, prefiltered for each roughness, its irradiance projected to
/// L2 spherical harmonics, and how many captures they have held. The
/// environment's capture fills them on the GPU and inserts this once it has
/// captured the scene's sky; a scene without a sky has none.
///
/// `sh` holds [`ENVIRONMENT_SH_COEFFICIENTS`] `vec4<f32>`, each one's colour
/// in `xyz`, bound as a uniform or as storage. A white Lambertian surface
/// facing the unit normal `n` reflects, in cd/m^2, the irradiance over pi:
/// `c0 + c1 n.x + c2 n.y + c3 n.z + c4 n.x n.y + c5 n.y n.z
/// + c6 (3 n.z^2 - 1) + c7 n.x n.z + c8 (n.x^2 - n.y^2)`, the polynomials
/// `shaders/common/sh_l2.wgsl` gives. The first four are laid out as a
/// [`ProbeVolumeSample`](crate::ProbeVolumeSample)'s `l0` and `l1`.
#[derive(Clone)]
pub struct EnvironmentLighting {
    pub cube: IblPrefilteredEnv,
    pub sh: Buffer,
    /// Grows with each capture, so a reader that copies the cube or the
    /// coefficients knows to copy them again.
    pub version: u64,
}

impl Resource for EnvironmentLighting {}

/// Fraction of each atmosphere light reaching the current view. Values are
/// dimensionless and do not contain exposure. A scene without an atmosphere
/// leaves both lights unchanged. The environment prepares this for every
/// output; lighting binds a snapshot for that output's passes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct AtmosphereTransmittance {
    /// Primary, then secondary; RGB transmittance and unused padding.
    pub lights: [[f32; 4]; 2],
}

impl Default for AtmosphereTransmittance {
    fn default() -> Self {
        Self {
            lights: [[1.0, 1.0, 1.0, 0.0]; 2],
        }
    }
}

impl Resource for AtmosphereTransmittance {}
