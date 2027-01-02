use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn physics_query_default() {
    let q = PhysicsQueryFilter2D::default();
    assert!(q.layers.is_none());
    assert_eq!(q.trigger_mode, QueryTriggerMode2D::UseGlobal);
    assert!(q.ignore.is_none());
}

#[test]
fn trigger_mode_default_is_use_global() {
    assert_eq!(QueryTriggerMode2D::default(), QueryTriggerMode2D::UseGlobal);
}

#[test]
fn physics_hit_2d_copy_and_equality() {
    let hit = PhysicsHit2D {
        entity: Entity::new(1, 1),
        point: Vector2::new(1.0, 2.0),
        normal: Vector2::UNIT_Y,
        distance: 3.5,
    };
    let copied = hit;
    assert_eq!(hit, copied);
    assert_ne!(hit, PhysicsHit2D { distance: 4.0, ..hit });
}
