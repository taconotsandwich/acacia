use acacia_scripting_ffi::gated_component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        1 => gated_component_exists!(
            1,
            feature = "dimension-3d",
            world,
            entity,
            acacia_audio_mixer::components::AudioSource3D,
        ),
        2 => gated_component_exists!(
            2,
            feature = "dimension-3d",
            world,
            entity,
            acacia_audio_spatial::AudioListener3D,
        ),
        54 => gated_component_exists!(
            54,
            feature = "dimension-2d",
            world,
            entity,
            acacia_audio_mixer::components::AudioSource2D,
        ),
        55 => gated_component_exists!(
            55,
            feature = "dimension-2d",
            world,
            entity,
            acacia_audio_spatial::AudioListener2D,
        ),
        84 => acacia_scripting_ffi::component_exists!(84, world, entity, acacia_audio_spatial::AudioRoom),
        85 => acacia_scripting_ffi::component_exists!(85, world, entity, acacia_audio_spatial::AudioPortal),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod tests;
