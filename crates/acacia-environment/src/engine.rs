//! Engine-facing whole-component forms and cubemap helpers for environment
//! components.

use acacia_core::AssetId;

pub use crate::atmosphere_component::AtmosphereFields;
pub use crate::clouds::CloudFields;
pub use crate::fog::FogFields;
use crate::sky_cubemap::SkyCubemap;

/// Return the six face asset ids of `sky` in cube layer order:
/// +X, -X, +Y, -Y, +Z, -Z.
pub fn sky_cubemap_faces(sky: &SkyCubemap) -> [AssetId; 6] {
    sky.faces()
}

/// Return the six face asset ids of `sky` when all six faces are set.
pub fn sky_cubemap(sky: &SkyCubemap) -> Option<[AssetId; 6]> {
    sky.cubemap()
}
