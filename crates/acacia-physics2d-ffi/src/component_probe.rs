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
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        35 => component_exists!(
            35,
            acacia_physics2d::Rigidbody2D,
            world
                .get_component::<acacia_physics2d::Rigidbody2D>(entity)
                .is_some()
        ),
        42 => component_exists!(
            42,
            acacia_physics2d::CharacterController2D,
            world
                .get_component::<acacia_physics2d::CharacterController2D>(entity)
                .is_some()
        ),
        43 => component_exists!(
            43,
            acacia_physics2d::Collider2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Collider2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Collider2D::Circle { .. })
            )
        ),
        44 => component_exists!(
            44,
            acacia_physics2d::Collider2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Collider2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Collider2D::Box { .. })
            )
        ),
        45 => component_exists!(
            45,
            acacia_physics2d::Collider2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Collider2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Collider2D::Capsule { .. })
            )
        ),
        46 => component_exists!(
            46,
            acacia_physics2d::Collider2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Collider2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Collider2D::Polygon { .. })
            )
        ),
        47 => component_exists!(
            47,
            acacia_physics2d::Collider2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Collider2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Collider2D::Edge { .. })
            )
        ),
        48 => component_exists!(
            48,
            acacia_physics2d::Joint2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Joint2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Joint2D {
                    joint_type: acacia_physics2d::JointType2D::Fixed,
                    ..
                })
            )
        ),
        49 => component_exists!(
            49,
            acacia_physics2d::Joint2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Joint2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Joint2D {
                    joint_type: acacia_physics2d::JointType2D::Revolute { .. },
                    ..
                })
            )
        ),
        50 => component_exists!(
            50,
            acacia_physics2d::Joint2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Joint2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Joint2D {
                    joint_type: acacia_physics2d::JointType2D::Prismatic { .. },
                    ..
                })
            )
        ),
        51 => component_exists!(
            51,
            acacia_physics2d::Joint2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Joint2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Joint2D {
                    joint_type: acacia_physics2d::JointType2D::Distance { .. },
                    ..
                })
            )
        ),
        52 => component_exists!(
            52,
            acacia_physics2d::Joint2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Joint2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Joint2D {
                    joint_type: acacia_physics2d::JointType2D::Spring { .. },
                    ..
                })
            )
        ),
        _ => None,
    }
}
