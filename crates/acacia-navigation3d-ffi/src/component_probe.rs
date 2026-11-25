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
        56 => component_exists!(
            56,
            acacia_navigation3d::NavMeshAgent3D,
            world
                .get_component::<acacia_navigation3d::NavMeshAgent3D>(entity)
                .is_some()
        ),
        57 => component_exists!(
            57,
            acacia_navigation3d::NavMeshSurface3D,
            world
                .get_component::<acacia_navigation3d::NavMeshSurface3D>(entity)
                .is_some()
        ),
        58 => component_exists!(
            58,
            acacia_navigation3d::NavMeshObstacle3D,
            world
                .get_component::<acacia_navigation3d::NavMeshObstacle3D>(entity)
                .is_some()
        ),
        _ => None,
    }
}
