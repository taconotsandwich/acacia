pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        3 => gated_component_exists!(
            3,
            feature = "acacia-physics3d",
            acacia_physics3d::Collider3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Collider3D>(entity)
                    .as_deref(),
                Some(acacia_physics3d::Collider3D::Box { .. })
            )
        ),
        4 => gated_component_exists!(
            4,
            feature = "acacia-physics3d",
            acacia_physics3d::Collider3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Collider3D>(entity)
                    .as_deref(),
                Some(acacia_physics3d::Collider3D::Sphere { .. })
            )
        ),
        5 => gated_component_exists!(
            5,
            feature = "acacia-physics3d",
            acacia_physics3d::Collider3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Collider3D>(entity)
                    .as_deref(),
                Some(acacia_physics3d::Collider3D::Capsule { .. })
            )
        ),
        6 => gated_component_exists!(
            6,
            feature = "acacia-physics3d",
            acacia_physics3d::Collider3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Collider3D>(entity)
                    .as_deref(),
                Some(acacia_physics3d::Collider3D::Cylinder { .. })
            )
        ),
        7 => gated_component_exists!(
            7,
            feature = "acacia-physics3d",
            acacia_physics3d::Collider3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Collider3D>(entity)
                    .as_deref(),
                Some(acacia_physics3d::Collider3D::Cone { .. })
            )
        ),
        8 => gated_component_exists!(
            8,
            feature = "acacia-physics3d",
            acacia_physics3d::Collider3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Collider3D>(entity)
                    .as_deref(),
                Some(
                    acacia_physics3d::Collider3D::ConvexHull { .. }
                        | acacia_physics3d::Collider3D::TriMesh { .. }
                )
            )
        ),
        9 => gated_component_exists!(
            9,
            feature = "acacia-physics3d",
            acacia_physics3d::Collider3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Collider3D>(entity)
                    .as_deref(),
                Some(acacia_physics3d::Collider3D::Heightfield { .. })
            )
        ),
        10 => gated_component_exists!(
            10,
            feature = "acacia-physics3d",
            acacia_physics3d::CharacterController3D,
            world
                .get_component::<acacia_physics3d::CharacterController3D>(entity)
                .is_some()
        ),
        19 => gated_component_exists!(
            19,
            feature = "acacia-physics3d",
            acacia_physics3d::Rigidbody3D,
            world
                .get_component::<acacia_physics3d::Rigidbody3D>(entity)
                .is_some()
        ),
        21 => gated_component_exists!(
            21,
            feature = "acacia-physics3d",
            acacia_physics3d::Joint3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Joint3D>(entity)
                    .as_deref(),
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Fixed,
                    ..
                })
            )
        ),
        22 => gated_component_exists!(
            22,
            feature = "acacia-physics3d",
            acacia_physics3d::Joint3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Joint3D>(entity)
                    .as_deref(),
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Revolute { .. },
                    ..
                })
            )
        ),
        23 => gated_component_exists!(
            23,
            feature = "acacia-physics3d",
            acacia_physics3d::Joint3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Joint3D>(entity)
                    .as_deref(),
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Prismatic { .. },
                    ..
                })
            )
        ),
        24 => gated_component_exists!(
            24,
            feature = "acacia-physics3d",
            acacia_physics3d::Joint3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Joint3D>(entity)
                    .as_deref(),
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Spherical { .. },
                    ..
                })
            )
        ),
        25 => gated_component_exists!(
            25,
            feature = "acacia-physics3d",
            acacia_physics3d::Joint3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Joint3D>(entity)
                    .as_deref(),
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Rope { .. },
                    ..
                })
            )
        ),
        26 => gated_component_exists!(
            26,
            feature = "acacia-physics3d",
            acacia_physics3d::Joint3D,
            matches!(
                world
                    .get_component::<acacia_physics3d::Joint3D>(entity)
                    .as_deref(),
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Spring { .. },
                    ..
                })
            )
        ),
        _ => None,
    }
}
