/// Resolve managed component `$kind` to `$ty` when `$cfg` holds. C# gives the
/// kind an `Enabled` property from its bindgen flag, so the build fails when
/// that flag and `$ty`'s own enablement declaration disagree.
macro_rules! gated_component_exists {
    ($kind:literal, $cfg:meta, $ty:ty, $exists:expr) => {{
        #[cfg($cfg)]
        {
            const _: () = assert!(
                <$ty as acacia_ecs::Component>::ENABLEABLE
                    == acacia_scripting_ffi::ffi::component_probe::managed_component_enableable(
                        $kind
                    ),
                concat!(
                    "the bindgen enableable flag of managed component kind ",
                    stringify!($kind),
                    " disagrees with the enablement ",
                    stringify!($ty),
                    " declares"
                )
            );
            Some((acacia_core::ComponentTypeId::of::<$ty>(), $exists))
        }
        #[cfg(not($cfg))]
        {
            None
        }
    }};
}

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        1 => gated_component_exists!(
            1,
            feature = "dimension-3d",
            acacia_audio_mixer::components::AudioSource3D,
            world
                .get_component::<acacia_audio_mixer::components::AudioSource3D>(entity)
                .is_some()
        ),
        2 => gated_component_exists!(
            2,
            feature = "dimension-3d",
            acacia_audio_spatial::AudioListener3D,
            world
                .get_component::<acacia_audio_spatial::AudioListener3D>(entity)
                .is_some()
        ),
        54 => gated_component_exists!(
            54,
            feature = "dimension-2d",
            acacia_audio_mixer::components::AudioSource2D,
            world
                .get_component::<acacia_audio_mixer::components::AudioSource2D>(entity)
                .is_some()
        ),
        55 => gated_component_exists!(
            55,
            feature = "dimension-2d",
            acacia_audio_spatial::AudioListener2D,
            world
                .get_component::<acacia_audio_spatial::AudioListener2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod tests;
