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
        37 => component_exists!(
            37,
            acacia_light2d::PointLight2D,
            world
                .get_component::<acacia_light2d::PointLight2D>(entity)
                .is_some()
        ),
        38 => component_exists!(
            38,
            acacia_light2d::DirectionalLight2D,
            world
                .get_component::<acacia_light2d::DirectionalLight2D>(entity)
                .is_some()
        ),
        39 => component_exists!(
            39,
            acacia_light2d::AmbientLight2D,
            world
                .get_component::<acacia_light2d::AmbientLight2D>(entity)
                .is_some()
        ),
        40 => component_exists!(
            40,
            acacia_light2d::ShadowCaster2D,
            world
                .get_component::<acacia_light2d::ShadowCaster2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
