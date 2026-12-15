use super::*;

#[test]
fn raycast_hit_construction() {
    let hit = PhysicsHit3D {
        entity: Entity::new(1, 1),
        point: Vec3::new(0.0, 1.0, 0.0),
        normal: Vec3::Y,
        distance: 5.0,
    };
    assert_eq!(hit.distance, 5.0);
}

#[test]
fn query_shape_variants() {
    let s = QueryShape3D::Sphere { radius: 1.0 };
    assert!(matches!(s, QueryShape3D::Sphere { .. }));
    let b = QueryShape3D::Box {
        half_extents: Vec3::ONE,
    };
    assert!(matches!(b, QueryShape3D::Box { .. }));
    let c = QueryShape3D::Capsule {
        half_height: 0.5,
        radius: 0.25,
    };
    assert!(matches!(c, QueryShape3D::Capsule { .. }));
}

#[test]
fn filter_defaults_to_all_layers_and_global_triggers() {
    let filter = PhysicsQueryFilter3D::default();
    assert_eq!(filter.layers, None);
    assert_eq!(filter.trigger_mode, QueryTriggerMode3D::UseGlobal);
    assert!(!filter.hit_backfaces);
    assert_eq!(filter.ignore, None);

    let masked = PhysicsQueryFilter3D::from_layer_mask(PhysicsLayerMask::new(0b1010));
    assert_eq!(masked.layers, Some(PhysicsLayerMask::new(0b1010)));
    assert_eq!(masked.trigger_mode, QueryTriggerMode3D::UseGlobal);
    assert!(!masked.hit_backfaces);
    assert_eq!(masked.ignore, None);
}

#[test]
fn filter_resolves_global_trigger_mode() {
    let filter = PhysicsQueryFilter3D::default();
    assert_eq!(
        filter.resolve_global_triggers(true).trigger_mode,
        QueryTriggerMode3D::Collide
    );
    assert_eq!(
        filter.resolve_global_triggers(false).trigger_mode,
        QueryTriggerMode3D::Ignore
    );
}
