use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn every_query_matches_membership_independently_of_contact_mask() {
    for membership in [0, 1, 6, 1 << 31] {
        for mask in [0, 1, u32::MAX] {
            let mut backend = RapierBackend2D::new();
            let entity = Entity::new(1, 1);
            let center = Vector2::new(5.0, 0.0);
            let collider = circle(1.0).with_filter(acacia_ecs::CollisionFilter::new(membership, mask));
            backend.sync_entity(entity, &Rigidbody2D::default(), center, 0.0, Some(&collider));
            backend.step(1.0 / 60.0, Vector2::ZERO);
            for layers in [
                acacia_ecs::PhysicsLayerMask::NONE,
                acacia_ecs::PhysicsLayerMask::new(1),
                acacia_ecs::PhysicsLayerMask::new(2),
                acacia_ecs::PhysicsLayerMask::new(1 << 31),
                acacia_ecs::PhysicsLayerMask::ALL,
            ] {
                let query = PhysicsQueryFilter2D::default().with_layers(layers);
                let expected = membership & layers.value() != 0;
                let shape = ColliderShape2D::circle(0.5);
                let found = [
                    backend.raycast(Vector2::ZERO, Vector2::UNIT_X, 10.0, query).is_some(),
                    !backend
                        .raycast_all(Vector2::ZERO, Vector2::UNIT_X, 10.0, query)
                        .is_empty(),
                    backend
                        .shape_cast(&shape, Vector2::ZERO, 0.0, Vector2::UNIT_X, 10.0, query)
                        .is_some(),
                    backend.depenetration(&shape, center + Vector2::UNIT_X, 0.0, 0.01, query) != Vector2::ZERO,
                    !backend.overlap_circle(center, 0.5, query).is_empty(),
                    !backend.overlap_box(center, Vector2::splat(0.5), 0.0, query).is_empty(),
                    !backend.point_inside(center, query).is_empty(),
                ];
                assert_eq!(
                    found, [expected; 7],
                    "membership={membership:#x}, mask={mask:#x}, query={layers:?}"
                );
            }
        }
    }
}
