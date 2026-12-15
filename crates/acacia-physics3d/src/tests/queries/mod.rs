use super::*;

#[test]
fn raycast_hit_construction() {
    let hit = PhysicsHit3D {
        entity: Entity::new(1, 1),
        point: Vec3::new(0.0, 1.0, 0.0),
        normal: Vec3::Y,
        distance: 5.0,
    };
    let copied = hit;
    assert_eq!(hit, copied);
    assert_eq!(hit.distance, 5.0);
    assert_ne!(hit, PhysicsHit3D { distance: 6.0, ..hit });
}

#[test]
fn query_shape_variants() {
    let s = QueryShape3D::Sphere { radius: 1.0 };
    let s_copy = s;
    assert_eq!(s, s_copy);
    assert_ne!(s, QueryShape3D::Sphere { radius: 2.0 });
    assert!(matches!(s, QueryShape3D::Sphere { .. }));
    let b = QueryShape3D::Box {
        half_extents: Vec3::ONE,
    };
    assert_ne!(s, b);
    assert!(matches!(b, QueryShape3D::Box { .. }));
    let c = QueryShape3D::Capsule {
        half_height: 0.5,
        radius: 0.25,
    };
    let c_copy = c;
    assert_eq!(c, c_copy);
    assert!(matches!(c, QueryShape3D::Capsule { .. }));
}

#[test]
fn filter_defaults_to_all_layers_and_global_triggers() {
    let filter = PhysicsQueryFilter3D::default();
    assert_eq!(filter.layers, None);
    assert_eq!(filter.trigger_mode, QueryTriggerMode3D::UseGlobal);
    assert!(!filter.hit_backfaces);
    assert_eq!(filter.ignore, None);

    let masked = PhysicsQueryFilter3D {
        layers: Some(PhysicsLayerMask::new(0b1010)),
        ..PhysicsQueryFilter3D::default()
    };
    assert_eq!(masked.layers, Some(PhysicsLayerMask::new(0b1010)));
    assert_eq!(masked.trigger_mode, QueryTriggerMode3D::UseGlobal);
    assert!(!masked.hit_backfaces);
    assert_eq!(masked.ignore, None);
}
