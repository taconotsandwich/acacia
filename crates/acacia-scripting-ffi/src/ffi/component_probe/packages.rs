pub(super) fn register() {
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
}
