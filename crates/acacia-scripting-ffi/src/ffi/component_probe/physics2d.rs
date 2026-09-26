pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        35 => gated_component_exists!(
            feature = "acacia-physics2d",
            acacia_physics2d::Rigidbody2D,
            world
                .get_component::<acacia_physics2d::Rigidbody2D>(entity)
                .is_some()
        ),
        41 => gated_component_exists!(
            feature = "acacia-physics2d",
            acacia_physics2d::Layers2D,
            world
                .get_component::<acacia_physics2d::Layers2D>(entity)
                .is_some()
        ),
        42 => gated_component_exists!(
            feature = "acacia-physics2d",
            acacia_physics2d::CharacterController2D,
            world
                .get_component::<acacia_physics2d::CharacterController2D>(entity)
                .is_some()
        ),
        43 => gated_component_exists!(
            feature = "acacia-physics2d",
            acacia_physics2d::Collider2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Collider2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Collider2D::Circle { .. })
            )
        ),
        44 => gated_component_exists!(
            feature = "acacia-physics2d",
            acacia_physics2d::Collider2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Collider2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Collider2D::Box { .. })
            )
        ),
        45 => gated_component_exists!(
            feature = "acacia-physics2d",
            acacia_physics2d::Collider2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Collider2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Collider2D::Capsule { .. })
            )
        ),
        46 => gated_component_exists!(
            feature = "acacia-physics2d",
            acacia_physics2d::Collider2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Collider2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Collider2D::Polygon { .. })
            )
        ),
        47 => gated_component_exists!(
            feature = "acacia-physics2d",
            acacia_physics2d::Collider2D,
            matches!(
                world
                    .get_component::<acacia_physics2d::Collider2D>(entity)
                    .as_deref(),
                Some(acacia_physics2d::Collider2D::Edge { .. })
            )
        ),
        48 => gated_component_exists!(
            feature = "acacia-physics2d",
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
        49 => gated_component_exists!(
            feature = "acacia-physics2d",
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
        50 => gated_component_exists!(
            feature = "acacia-physics2d",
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
        51 => gated_component_exists!(
            feature = "acacia-physics2d",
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
        52 => gated_component_exists!(
            feature = "acacia-physics2d",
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
