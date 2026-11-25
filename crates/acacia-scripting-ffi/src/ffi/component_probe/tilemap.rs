pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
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
