pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<bool> {
    let _ = (world, entity);

    match kind {
        1 => gated_component_exists!(
            all(feature = "acacia-audio", feature = "internal-core3d"),
            world
                .get_component::<acacia_audio::AudioSource3D>(entity)
                .is_some()
        ),
        2 => gated_component_exists!(
            all(feature = "acacia-audio", feature = "internal-core3d"),
            world
                .get_component::<acacia_audio::AudioListener3D>(entity)
                .is_some()
        ),
        54 => gated_component_exists!(
            all(feature = "acacia-audio", feature = "internal-core2d"),
            world
                .get_component::<acacia_audio::AudioSource2D>(entity)
                .is_some()
        ),
        55 => gated_component_exists!(
            all(feature = "acacia-audio", feature = "internal-core2d"),
            world
                .get_component::<acacia_audio::AudioListener2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
