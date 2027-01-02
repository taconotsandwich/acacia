use acacia_core::engine::EntityBits;
use acacia_ecs::World;
use acacia_ecs::system::function_system::{IntoSystem, System};

use super::*;
use crate::ColliderShape3D;
use crate::test_support::{Queries, Query, TestBackend};

#[test]
fn shape_to_query_capsule() {
    let shape = CharacterShape3D::Capsule {
        half_height: 0.5,
        radius: 0.3,
    };
    let query = shape_to_query(&shape).expect("the shape has a collider form");
    assert!(matches!(
        query,
        ColliderShape3D::Capsule { half_height, radius }
            if (half_height - 0.5).abs() < 1e-6 && (radius - 0.3).abs() < 1e-6
    ));
}

#[test]
fn shape_to_query_box() {
    let shape = CharacterShape3D::Box {
        half_extents: Vector3::ONE,
    };
    let query = shape_to_query(&shape).expect("the shape has a collider form");
    assert!(matches!(query, ColliderShape3D::Box { half_extents } if half_extents == Vector3::ONE));
}

#[test]
fn character_move_3d_ignores_character_entity_in_world_queries() {
    let queries = Queries::default();
    let mut world = World::new();
    world.register_component::<CharacterController3D>("CharacterController3D");
    world.register_component::<Transform3D>("Transform3D");
    world.insert_resource(PhysicsWorld3D::from_backend(Box::new(TestBackend::recording(&queries))));
    world.insert_resource(CharacterMotionBuffer3D::new());

    let character = world.spawn();
    world.add_component(character, CharacterController3D::default());
    world.add_component(character, Transform3D::identity());
    world
        .resource_mut::<CharacterMotionBuffer3D>()
        .move_by(character, Vector3::new(0.5, 0.0, 0.0));

    let mut system = character_move_3d.into_system();
    system.initialize(&mut world);
    system.run(&mut world);

    let recorded = queries.take();
    assert!(!recorded.is_empty(), "character move should query the physics world");
    let mut saw_depenetration = false;
    let mut saw_shape_cast = false;
    for query in &recorded {
        match query {
            Query::Depenetration { filter, .. } => {
                saw_depenetration = true;
                assert_eq!(
                    filter.ignore,
                    Some(character),
                    "depenetration query must ignore the character entity"
                );
            }
            Query::ShapeCast { filter, .. } => {
                saw_shape_cast = true;
                assert_eq!(
                    filter.ignore,
                    Some(character),
                    "shape cast query must ignore the character entity"
                );
            }
            other => panic!("unexpected query during character_move_3d: {other:?}"),
        }
    }
    assert!(saw_depenetration, "expected at least one depenetration query");
    assert!(saw_shape_cast, "expected at least one shape cast query");
}

#[test]
fn resolve_motion_forwards_self_entity_to_queries() {
    let queries = Queries::default();
    let physics_world = PhysicsWorld3D::from_backend(Box::new(TestBackend::recording(&queries)));
    let controller = CharacterController3D::default();
    let entity = Entity::new(11, 1);

    let _ = resolve_motion(
        &controller,
        Vector3::ZERO,
        Vector3::new(0.5, 0.0, 0.0),
        &physics_world,
        Some(entity),
    );
    let recorded = queries.take();
    assert!(!recorded.is_empty());
    assert!(recorded.iter().all(|query| match query {
        Query::Depenetration { filter, .. } | Query::ShapeCast { filter, .. } => filter.ignore == Some(entity),
        _ => false,
    }));

    let _ = resolve_motion(
        &controller,
        Vector3::ZERO,
        Vector3::new(0.5, 0.0, 0.0),
        &physics_world,
        None,
    );
    let recorded = queries.take();
    assert!(!recorded.is_empty());
    assert!(recorded.iter().all(|query| match query {
        Query::Depenetration { filter, .. } | Query::ShapeCast { filter, .. } => filter.ignore.is_none(),
        _ => false,
    }));
}
