macro_rules! component_exists {
    ($kind:literal, $ty:ty, $exists:expr) => {{
        const _: () = assert!(
            <$ty as acacia_ecs::Component>::ENABLEABLE
                == acacia_scripting_ffi::ffi::component_probe::managed_component_enableable($kind),
            concat!(
                "the bindgen enableable flag of managed component kind ",
                stringify!($kind),
                " disagrees with the enablement ",
                stringify!($ty),
                " declares"
            )
        );
        Some((acacia_core::ComponentTypeId::of::<$ty>(), $exists))
    }};
}

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        73 => component_exists!(
            73,
            acacia_environment::Atmosphere,
            world
                .get_component::<acacia_environment::Atmosphere>(entity)
                .is_some()
        ),
        74 => component_exists!(
            74,
            acacia_environment::SkyCubemap,
            world
                .get_component::<acacia_environment::SkyCubemap>(entity)
                .is_some()
        ),
        75 => component_exists!(
            75,
            acacia_environment::VolumetricClouds,
            world
                .get_component::<acacia_environment::VolumetricClouds>(entity)
                .is_some()
        ),
        83 => component_exists!(
            83,
            acacia_environment::VolumetricFog,
            world
                .get_component::<acacia_environment::VolumetricFog>(entity)
                .is_some()
        ),
        _ => None,
    }
}
