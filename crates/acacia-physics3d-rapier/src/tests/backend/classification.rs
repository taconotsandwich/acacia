use super::*;
use acacia_core::engine::EntityBits;
use acacia_physics3d::queries::PhysicsQueryFilter3D;

#[test]
fn every_query_matches_membership_independently_of_contact_mask() {
    for membership in [0, 1, 6, 1 << 31] {
        for mask in [0, 1, u32::MAX] {
            let mut backend = RapierBackend3D::new();
            let entity = Entity::new(1, 1);
            let center = Vector3::new(5.0, 0.0, 0.0);
            let body = backend.insert_body(
                entity,
                RigidBodyBuilder::fixed()
                    .translation(Vector::new(5.0, 0.0, 0.0))
                    .build(),
            );
            let groups = InteractionGroups::new(
                Group::from_bits_retain(membership),
                Group::from_bits_retain(mask),
                InteractionTestMode::And,
            );
            backend.insert_collider(
                entity,
                ColliderBuilder::ball(1.0).collision_groups(groups).build(),
                body,
            );
            step_world(&mut backend, 1);
            for layer_mask in [0, 1, 2, 1 << 31, u32::MAX] {
                let query = PhysicsQueryFilter3D {
                    layers: Some(acacia_physics3d::PhysicsLayerMask::new(layer_mask)),
                    ..Default::default()
                };
                let expected = membership & layer_mask != 0;
                let shape = ColliderShape3D::Sphere { radius: 0.5 };
                let found = [
                    backend.raycast(Vector3::ZERO, Vector3::UNIT_X, 10.0, query).is_some(),
                    !backend
                        .raycast_all(Vector3::ZERO, Vector3::UNIT_X, 10.0, query)
                        .is_empty(),
                    backend
                        .shape_cast(
                            &shape,
                            Vector3::ZERO,
                            Quaternion::IDENTITY,
                            Vector3::UNIT_X,
                            10.0,
                            query,
                        )
                        .is_some(),
                    backend.depenetration(&shape, center + Vector3::UNIT_X, Quaternion::IDENTITY, 0.01, query)
                        != Vector3::ZERO,
                    !backend.overlap_sphere(center, 0.5, query).is_empty(),
                    !backend
                        .overlap_box(center, Vector3::splat(0.5), Quaternion::IDENTITY, query)
                        .is_empty(),
                    !backend
                        .overlap_capsule(center, 0.5, 0.5, Quaternion::IDENTITY, query)
                        .is_empty(),
                    !backend.point_inside(center, query).is_empty(),
                ];
                assert_eq!(
                    found, [expected; 8],
                    "membership={membership:#x}, mask={mask:#x}, query={layer_mask:#x}"
                );
            }
        }
    }
}
