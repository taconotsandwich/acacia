use acacia_scripting_ffi::component_exists;

pub(crate) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        3 => component_exists!(
            3,
            acacia_physics3d::Collider3D,
            matches!(
                world.get_component::<acacia_physics3d::Collider3D>(entity).as_deref(),
                Some(acacia_physics3d::Collider3D::Box { .. })
            )
        ),
        4 => component_exists!(
            4,
            acacia_physics3d::Collider3D,
            matches!(
                world.get_component::<acacia_physics3d::Collider3D>(entity).as_deref(),
                Some(acacia_physics3d::Collider3D::Sphere { .. })
            )
        ),
        5 => component_exists!(
            5,
            acacia_physics3d::Collider3D,
            matches!(
                world.get_component::<acacia_physics3d::Collider3D>(entity).as_deref(),
                Some(acacia_physics3d::Collider3D::Capsule { .. })
            )
        ),
        6 => component_exists!(
            6,
            acacia_physics3d::Collider3D,
            matches!(
                world.get_component::<acacia_physics3d::Collider3D>(entity).as_deref(),
                Some(acacia_physics3d::Collider3D::Cylinder { .. })
            )
        ),
        7 => component_exists!(
            7,
            acacia_physics3d::Collider3D,
            matches!(
                world.get_component::<acacia_physics3d::Collider3D>(entity).as_deref(),
                Some(acacia_physics3d::Collider3D::Cone { .. })
            )
        ),
        8 => component_exists!(
            8,
            acacia_physics3d::Collider3D,
            matches!(
                world.get_component::<acacia_physics3d::Collider3D>(entity).as_deref(),
                Some(acacia_physics3d::Collider3D::ConvexHull { .. } | acacia_physics3d::Collider3D::TriMesh { .. })
            )
        ),
        9 => component_exists!(
            9,
            acacia_physics3d::Collider3D,
            matches!(
                world.get_component::<acacia_physics3d::Collider3D>(entity).as_deref(),
                Some(acacia_physics3d::Collider3D::Heightfield { .. })
            )
        ),
        10 => component_exists!(
            10,
            acacia_physics3d::CharacterController3D,
            world
                .get_component::<acacia_physics3d::CharacterController3D>(entity)
                .is_some()
        ),
        19 => component_exists!(
            19,
            acacia_physics3d::Rigidbody3D,
            world.get_component::<acacia_physics3d::Rigidbody3D>(entity).is_some()
        ),
        21 => component_exists!(
            21,
            acacia_physics3d::Joint3D,
            matches!(
                world.get_component::<acacia_physics3d::Joint3D>(entity).as_deref(),
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Fixed,
                    ..
                })
            )
        ),
        22 => component_exists!(
            22,
            acacia_physics3d::Joint3D,
            matches!(
                world.get_component::<acacia_physics3d::Joint3D>(entity).as_deref(),
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Revolute { .. },
                    ..
                })
            )
        ),
        23 => component_exists!(
            23,
            acacia_physics3d::Joint3D,
            matches!(
                world.get_component::<acacia_physics3d::Joint3D>(entity).as_deref(),
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Prismatic { .. },
                    ..
                })
            )
        ),
        24 => component_exists!(
            24,
            acacia_physics3d::Joint3D,
            matches!(
                world.get_component::<acacia_physics3d::Joint3D>(entity).as_deref(),
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Spherical { .. },
                    ..
                })
            )
        ),
        25 => component_exists!(
            25,
            acacia_physics3d::Joint3D,
            matches!(
                world.get_component::<acacia_physics3d::Joint3D>(entity).as_deref(),
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Rope { .. },
                    ..
                })
            )
        ),
        26 => component_exists!(
            26,
            acacia_physics3d::Joint3D,
            matches!(
                world.get_component::<acacia_physics3d::Joint3D>(entity).as_deref(),
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Spring { .. },
                    ..
                })
            )
        ),
        _ => None,
    }
}
