pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<bool> {
    let _ = (world, entity);

    match kind {
        11 => gated_component_exists!(
            feature = "acacia-cloth",
            world
                .get_component::<acacia_cloth::ClothData>(entity)
                .is_some()
        ),
        20 => gated_component_exists!(
            feature = "acacia-ui",
            world.get_component::<acacia_ui::UICanvas>(entity).is_some()
        ),
        65 => gated_component_exists!(
            feature = "acacia-video",
            world
                .get_component::<acacia_video::VideoPlayer>(entity)
                .is_some()
        ),
        _ => None,
    }
}
