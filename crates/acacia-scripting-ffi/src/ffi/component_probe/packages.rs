pub(super) fn register() {
    #[cfg(feature = "acacia-cloth")]
    {
        struct Kind11;
        super::register_component_probe::<Kind11>(|world, entity, kind| match kind {
            11 => gated_component_exists!(
                11,
                feature = "acacia-cloth",
                acacia_cloth::ClothData,
                world
                    .get_component::<acacia_cloth::ClothData>(entity)
                    .is_some()
            ),
            _ => None,
        });
    }
    #[cfg(feature = "acacia-ui")]
    {
        struct Kind20;
        super::register_component_probe::<Kind20>(|world, entity, kind| match kind {
            20 => gated_component_exists!(
                20,
                feature = "acacia-ui",
                acacia_ui::UICanvas,
                world.get_component::<acacia_ui::UICanvas>(entity).is_some()
            ),
            _ => None,
        });
    }
    #[cfg(feature = "acacia-ui")]
    {
        struct Kind65;
        super::register_component_probe::<Kind65>(|world, entity, kind| match kind {
            65 => gated_component_exists!(
                65,
                feature = "acacia-ui",
                acacia_ui::TextRenderer,
                crate::ffi::ui::text_renderer_exists(world, entity)
            ),
            _ => None,
        });
    }
    #[cfg(feature = "acacia-environment3d")]
    {
        struct Kind73;
        super::register_component_probe::<Kind73>(|world, entity, kind| match kind {
            73 => gated_component_exists!(
                73,
                feature = "acacia-environment3d",
                acacia_environment::Atmosphere,
                world
                    .get_component::<acacia_environment::Atmosphere>(entity)
                    .is_some()
            ),
            _ => None,
        });
    }
    #[cfg(feature = "acacia-environment3d")]
    {
        struct Kind74;
        super::register_component_probe::<Kind74>(|world, entity, kind| match kind {
            74 => gated_component_exists!(
                74,
                feature = "acacia-environment3d",
                acacia_environment::SkyCubemap,
                world
                    .get_component::<acacia_environment::SkyCubemap>(entity)
                    .is_some()
            ),
            _ => None,
        });
    }
    #[cfg(feature = "acacia-environment3d")]
    {
        struct Kind75;
        super::register_component_probe::<Kind75>(|world, entity, kind| match kind {
            75 => gated_component_exists!(
                75,
                feature = "acacia-environment3d",
                acacia_environment::VolumetricClouds,
                world
                    .get_component::<acacia_environment::VolumetricClouds>(entity)
                    .is_some()
            ),
            _ => None,
        });
    }
    #[cfg(feature = "acacia-water")]
    {
        struct Kind78;
        super::register_component_probe::<Kind78>(|world, entity, kind| match kind {
            78 => gated_component_exists!(
                78,
                feature = "acacia-water",
                acacia_water::WaterSurface,
                world
                    .get_component::<acacia_water::WaterSurface>(entity)
                    .is_some()
            ),
            _ => None,
        });
    }
    #[cfg(feature = "acacia-water")]
    {
        struct Kind79;
        super::register_component_probe::<Kind79>(|world, entity, kind| match kind {
            79 => gated_component_exists!(
                79,
                feature = "acacia-water",
                acacia_water::Buoyancy,
                world
                    .get_component::<acacia_water::Buoyancy>(entity)
                    .is_some()
            ),
            _ => None,
        });
    }
    #[cfg(feature = "acacia-terrain2d")]
    {
        struct Kind80;
        super::register_component_probe::<Kind80>(|world, entity, kind| match kind {
            80 => gated_component_exists!(
                80,
                feature = "acacia-terrain2d",
                acacia_terrain::terrain2d::Terrain2D,
                world
                    .get_component::<acacia_terrain::terrain2d::Terrain2D>(entity)
                    .is_some()
            ),
            _ => None,
        });
    }
    #[cfg(feature = "acacia-environment3d")]
    {
        struct Kind83;
        super::register_component_probe::<Kind83>(|world, entity, kind| match kind {
            83 => gated_component_exists!(
                83,
                feature = "acacia-environment3d",
                acacia_environment::VolumetricFog,
                world
                    .get_component::<acacia_environment::VolumetricFog>(entity)
                    .is_some()
            ),
            _ => None,
        });
    }
}
