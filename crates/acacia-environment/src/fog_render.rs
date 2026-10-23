use crate::VolumetricFog;
use acacia_core::Entity;
use acacia_ecs::{Active, Query, ResMut};
use acacia_render3d::VolumetricMedium;

pub(crate) fn prepare_fog(
    fogs: Query<'_, (Entity, &VolumetricFog), Active>,
    mut medium: ResMut<'_, VolumetricMedium>,
) {
    *medium = fogs
        .iter()
        .filter(|(_, fog)| fog.validate().is_ok())
        .min_by_key(|(entity, _)| *entity)
        .map(|(_, fog)| VolumetricMedium {
            density: fog.density,
            scattering: fog.scattering,
            absorption: fog.absorption,
            anisotropy: fog.anisotropy,
        })
        .unwrap_or_default();
}

#[cfg(test)]
#[path = "tests/fog_render.rs"]
mod tests;
