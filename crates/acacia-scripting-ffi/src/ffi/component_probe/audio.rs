pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        1 => gated_component_exists!(
            1,
            all(feature = "acacia-audio", feature = "dimension-3d"),
            acacia_audio::AudioSource3D,
            world
                .get_component::<acacia_audio::AudioSource3D>(entity)
                .is_some()
        ),
        2 => gated_component_exists!(
            2,
            all(feature = "acacia-audio", feature = "dimension-3d"),
            acacia_audio::AudioListener3D,
            world
                .get_component::<acacia_audio::AudioListener3D>(entity)
                .is_some()
        ),
        54 => gated_component_exists!(
            54,
            all(feature = "acacia-audio", feature = "dimension-2d"),
            acacia_audio::AudioSource2D,
            world
                .get_component::<acacia_audio::AudioSource2D>(entity)
                .is_some()
        ),
        55 => gated_component_exists!(
            55,
            all(feature = "acacia-audio", feature = "dimension-2d"),
            acacia_audio::AudioListener2D,
            world
                .get_component::<acacia_audio::AudioListener2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
