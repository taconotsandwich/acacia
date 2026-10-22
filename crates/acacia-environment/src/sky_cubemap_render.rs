//! Hands the scene's cubemap sky to the renderer.

use acacia_core::Entity;
use acacia_ecs::{Active, Query, ResMut};
use acacia_render3d::{AuthoredSkyCubemap, SkyCubemapSource};

use crate::SkyCubemap;

/// Write the cubemap sky the scene authors into [`AuthoredSkyCubemap`].
///
/// The sky is the enabled, valid [`SkyCubemap`] with all six faces set;
/// when several are, the one on the lowest entity. The resource changes
/// only when that sky does, so the skybox loader rebuilds the cubemap only
/// then. It runs before the frame renders, in edit mode too, and ahead of
/// the loader, which is an exclusive system of the same phase.
pub fn author_sky_cubemap(
    skies: Query<'_, (Entity, &SkyCubemap), Active>,
    mut authored: ResMut<'_, AuthoredSkyCubemap>,
) {
    let sky = skies
        .iter()
        .filter(|(_, sky)| sky.validate().is_ok())
        .filter_map(|(entity, sky)| {
            let faces = sky.cubemap()?;
            Some((
                entity,
                SkyCubemapSource {
                    faces,
                    luminance: sky.luminance,
                    rotation: sky.rotation,
                },
            ))
        })
        .min_by_key(|(entity, _)| *entity)
        .map(|(_, sky)| sky);
    if authored.0 != sky {
        authored.0 = sky;
    }
}

#[cfg(test)]
#[path = "tests/sky_cubemap_render/mod.rs"]
mod tests;
