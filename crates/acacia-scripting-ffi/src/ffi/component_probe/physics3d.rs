pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<bool> {
    let _ = (world, entity);

    match kind {
        3 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Collider>(entity),
                Some(acacia_physics::Collider::Box { .. })
            )
        ),
        4 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Collider>(entity),
                Some(acacia_physics::Collider::Sphere { .. })
            )
        ),
        5 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Collider>(entity),
                Some(acacia_physics::Collider::Capsule { .. })
            )
        ),
        6 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Collider>(entity),
                Some(acacia_physics::Collider::Cylinder { .. })
            )
        ),
        7 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Collider>(entity),
                Some(acacia_physics::Collider::Cone { .. })
            )
        ),
        8 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Collider>(entity),
                Some(
                    acacia_physics::Collider::ConvexHull { .. }
                        | acacia_physics::Collider::TriMesh { .. }
                )
            )
        ),
        9 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Collider>(entity),
                Some(acacia_physics::Collider::Heightfield { .. })
            )
        ),
        10 => gated_component_exists!(
            feature = "acacia-physics3d",
            world
                .get_component::<acacia_physics::CharacterController3D>(entity)
                .is_some()
        ),
        19 => gated_component_exists!(
            feature = "acacia-physics3d",
            world
                .get_component::<acacia_physics::Rigidbody3D>(entity)
                .is_some()
        ),
        21 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Joint>(entity),
                Some(acacia_physics::Joint {
                    joint_type: acacia_physics::JointType::Fixed,
                    ..
                })
            )
        ),
        22 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Joint>(entity),
                Some(acacia_physics::Joint {
                    joint_type: acacia_physics::JointType::Revolute { .. },
                    ..
                })
            )
        ),
        23 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Joint>(entity),
                Some(acacia_physics::Joint {
                    joint_type: acacia_physics::JointType::Prismatic { .. },
                    ..
                })
            )
        ),
        24 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Joint>(entity),
                Some(acacia_physics::Joint {
                    joint_type: acacia_physics::JointType::Spherical { .. },
                    ..
                })
            )
        ),
        25 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Joint>(entity),
                Some(acacia_physics::Joint {
                    joint_type: acacia_physics::JointType::Rope { .. },
                    ..
                })
            )
        ),
        26 => gated_component_exists!(
            feature = "acacia-physics3d",
            matches!(
                world.get_component::<acacia_physics::Joint>(entity),
                Some(acacia_physics::Joint {
                    joint_type: acacia_physics::JointType::Spring { .. },
                    ..
                })
            )
        ),
        _ => None,
    }
}
