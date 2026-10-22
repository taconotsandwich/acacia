pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        11 => gated_component_exists!(
            11,
            feature = "acacia-cloth",
            acacia_cloth::ClothData,
            world
                .get_component::<acacia_cloth::ClothData>(entity)
                .is_some()
        ),
        20 => gated_component_exists!(
            20,
            feature = "acacia-ui",
            acacia_ui::UICanvas,
            world.get_component::<acacia_ui::UICanvas>(entity).is_some()
        ),
        65 => gated_component_exists!(
            65,
            feature = "acacia-ui",
            acacia_ui::TextRenderer,
            crate::ffi::ui::text_renderer_exists(world, entity)
        ),
        68 => gated_component_exists!(
            68,
            feature = "acacia-terrain2d",
            acacia_terrain::terrain2d::Terrain2D,
            world
                .get_component::<acacia_terrain::terrain2d::Terrain2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
