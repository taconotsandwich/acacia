pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        37 => gated_component_exists!(
            37,
            feature = "acacia-lighting2d",
            acacia_light2d::PointLight2D,
            world
                .get_component::<acacia_light2d::PointLight2D>(entity)
                .is_some()
        ),
        38 => gated_component_exists!(
            38,
            feature = "acacia-lighting2d",
            acacia_light2d::DirectionalLight2D,
            world
                .get_component::<acacia_light2d::DirectionalLight2D>(entity)
                .is_some()
        ),
        39 => gated_component_exists!(
            39,
            feature = "acacia-lighting2d",
            acacia_light2d::AmbientLight2D,
            world
                .get_component::<acacia_light2d::AmbientLight2D>(entity)
                .is_some()
        ),
        40 => gated_component_exists!(
            40,
            feature = "acacia-lighting2d",
            acacia_light2d::ShadowCaster2D,
            world
                .get_component::<acacia_light2d::ShadowCaster2D>(entity)
                .is_some()
        ),
        61 => gated_component_exists!(
            61,
            feature = "acacia-tilemap",
            acacia_tilemap::Tilemap2D,
            world
                .get_component::<acacia_tilemap::Tilemap2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
