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
        78 => component_exists!(
            78,
            acacia_water::WaterSurface,
            world
                .get_component::<acacia_water::WaterSurface>(entity)
                .is_some()
        ),
        79 => component_exists!(
            79,
            acacia_water::Buoyancy,
            world
                .get_component::<acacia_water::Buoyancy>(entity)
                .is_some()
        ),
        _ => None,
    }
}
