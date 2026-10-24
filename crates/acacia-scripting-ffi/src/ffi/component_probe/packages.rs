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
        73 => gated_component_exists!(
            73,
            feature = "acacia-environment3d",
            acacia_environment::Atmosphere,
            world
                .get_component::<acacia_environment::Atmosphere>(entity)
                .is_some()
        ),
        74 => gated_component_exists!(
            74,
            feature = "acacia-environment3d",
            acacia_environment::SkyCubemap,
            world
                .get_component::<acacia_environment::SkyCubemap>(entity)
                .is_some()
        ),
        75 => gated_component_exists!(
            75,
            feature = "acacia-environment3d",
            acacia_environment::VolumetricClouds,
            world
                .get_component::<acacia_environment::VolumetricClouds>(entity)
                .is_some()
        ),
        78 => gated_component_exists!(
            78,
            feature = "acacia-water",
            acacia_water::WaterSurface,
            world
                .get_component::<acacia_water::WaterSurface>(entity)
                .is_some()
        ),
        79 => gated_component_exists!(
            79,
            feature = "acacia-water",
            acacia_water::Buoyancy,
            world
                .get_component::<acacia_water::Buoyancy>(entity)
                .is_some()
        ),
        80 => gated_component_exists!(
            80,
            feature = "acacia-terrain2d",
            acacia_terrain::terrain2d::Terrain2D,
            world
                .get_component::<acacia_terrain::terrain2d::Terrain2D>(entity)
                .is_some()
        ),
        83 => gated_component_exists!(
            83,
            feature = "acacia-environment3d",
            acacia_environment::VolumetricFog,
            world
                .get_component::<acacia_environment::VolumetricFog>(entity)
                .is_some()
        ),
        _ => None,
    }
}
