use super::*;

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
fn query_shape_2d_copy_and_equality() {
    let circle = QueryShape2D::Circle { radius: 0.5 };
    let copied = circle;
    assert_eq!(circle, copied);
    assert_ne!(circle, QueryShape2D::Circle { radius: 1.0 });
    assert_ne!(
        circle,
        QueryShape2D::Box {
            half_extents: Vec2::splat(0.5),
        }
    );
    let capsule = QueryShape2D::Capsule {
        half_height: 0.5,
        radius: 0.25,
    };
    assert_eq!(
        capsule,
        QueryShape2D::Capsule {
            half_height: 0.5,
            radius: 0.25,
        }
    );
}

#[test]
fn physics_hit_2d_copy_and_equality() {
    let hit = PhysicsHit2D {
        entity: Entity::new(1, 1),
        point: Vec2::new(1.0, 2.0),
        normal: Vec2::Y,
        distance: 3.5,
    };
    let copied = hit;
    assert_eq!(hit, copied);
    assert_ne!(hit, PhysicsHit2D { distance: 4.0, ..hit });
}
