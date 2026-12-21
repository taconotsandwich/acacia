//! Engine-facing validation and cubemap helpers for environment components.

use acacia_core::AssetId;

use crate::atmosphere_component::{Atmosphere, InvalidAtmosphere};
use crate::clouds::{InvalidVolumetricClouds, VolumetricClouds};
use crate::fog::{InvalidVolumetricFog, VolumetricFog};
use crate::sky_cubemap::{InvalidSkyCubemap, SkyCubemap};

/// Validate an [`Atmosphere`] against the participating medium constraints.
pub fn validate_atmosphere(atmosphere: &Atmosphere) -> Result<(), InvalidAtmosphere> {
    atmosphere.validate()
}

/// Validate a [`VolumetricClouds`] layer.
pub fn validate_volumetric_clouds(clouds: &VolumetricClouds) -> Result<(), InvalidVolumetricClouds> {
    clouds.validate()
}

/// Validate a [`VolumetricFog`] medium.
pub fn validate_volumetric_fog(fog: &VolumetricFog) -> Result<(), InvalidVolumetricFog> {
    fog.validate()
}

/// Validate a [`SkyCubemap`] component.
pub fn validate_sky_cubemap(sky: &SkyCubemap) -> Result<(), InvalidSkyCubemap> {
    sky.validate()
}

/// Return the six face asset ids of `sky` in cube layer order:
/// +X, -X, +Y, -Y, +Z, -Z.
pub fn sky_cubemap_faces(sky: &SkyCubemap) -> [AssetId; 6] {
    sky.faces()
}

/// Return the six face asset ids of `sky` when all six faces are set.
pub fn sky_cubemap(sky: &SkyCubemap) -> Option<[AssetId; 6]> {
    sky.cubemap()
}
