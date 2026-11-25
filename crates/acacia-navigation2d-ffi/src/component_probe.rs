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
        62 => component_exists!(
            62,
            acacia_navigation2d::NavMeshAgent2D,
            world
                .get_component::<acacia_navigation2d::NavMeshAgent2D>(entity)
                .is_some()
        ),
        63 => component_exists!(
            63,
            acacia_navigation2d::NavMeshSurface2D,
            world
                .get_component::<acacia_navigation2d::NavMeshSurface2D>(entity)
                .is_some()
        ),
        64 => component_exists!(
            64,
            acacia_navigation2d::NavMeshObstacle2D,
            world
                .get_component::<acacia_navigation2d::NavMeshObstacle2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
