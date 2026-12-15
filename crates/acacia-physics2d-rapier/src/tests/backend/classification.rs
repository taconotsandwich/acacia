use super::*;

#[test]
fn every_query_matches_membership_independently_of_contact_mask() {
    for membership in [0, 1, 6, 1 << 31] {
        for mask in [0, 1, u32::MAX] {
            let mut backend = RapierBackend2D::new();
            let entity = Entity::new(1, 1);
            let center = Vec2::new(5.0, 0.0);
            let props = ColliderProps2D {
                filter: acacia_ecs::CollisionFilter { membership, mask },
                ..Default::default()
            };
            backend.sync_entity(
                entity,
                &Rigidbody2D::default(),
                center,
                0.0,
                Some(&Collider2D::circle(1.0)),
                Some(&props),
            );
            backend.step(1.0 / 60.0, Vec2::ZERO);
            for layers in [
                None,
                Some(acacia_physics2d::PhysicsLayerMask::new(0)),
                Some(acacia_physics2d::PhysicsLayerMask::new(1)),
                Some(acacia_physics2d::PhysicsLayerMask::new(2)),
                Some(acacia_physics2d::PhysicsLayerMask::new(1 << 31)),
                Some(acacia_physics2d::PhysicsLayerMask::ALL),
            ] {
                let query = PhysicsQueryFilter2D {
                    layers,
                    ..Default::default()
                };
                let expected = membership & layers.map_or(u32::MAX, acacia_physics2d::PhysicsLayerMask::value) != 0;
                let shape = QueryShape2D::Circle { radius: 0.5 };
                let found = [
                    backend.raycast(Vec2::ZERO, Vec2::X, 10.0, query).is_some(),
                    !backend.raycast_all(Vec2::ZERO, Vec2::X, 10.0, query).is_empty(),
                    backend
                        .shape_cast(shape, Vec2::ZERO, 0.0, Vec2::X, 10.0, query)
                        .is_some(),
                    backend.depenetration(shape, center + Vec2::X, 0.0, 0.01, query) != Vec2::ZERO,
                    !backend.overlap_circle(center, 0.5, query).is_empty(),
                    !backend.overlap_box(center, Vec2::splat(0.5), 0.0, query).is_empty(),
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
