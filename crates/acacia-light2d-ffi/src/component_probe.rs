use acacia_scripting_ffi::component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        37 => component_exists!(37, world, entity, acacia_light2d::PointLight2D),
        38 => component_exists!(38, world, entity, acacia_light2d::DirectionalLight2D),
        39 => component_exists!(39, world, entity, acacia_light2d::AmbientLight),
        40 => component_exists!(40, world, entity, acacia_light2d::ShadowCaster),
        98 => component_exists!(98, world, entity, acacia_light2d::SpotLight2D),
        _ => None,
    }
}
