use acacia_scripting_ffi::component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        73 => component_exists!(73, world, entity, acacia_environment::Atmosphere),
        74 => component_exists!(74, world, entity, acacia_environment::SkyCubemap),
        75 => component_exists!(75, world, entity, acacia_environment::VolumetricClouds),
        83 => component_exists!(83, world, entity, acacia_environment::VolumetricFog),
        _ => None,
    }
}
