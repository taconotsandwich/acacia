use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn raycast_hit_construction() {
    let hit = PhysicsHit3D {
        entity: Entity::new(1, 1),
        point: Vector3::new(0.0, 1.0, 0.0),
        normal: Vector3::UNIT_Y,
        distance: 5.0,
    };
    let copied = hit;
    assert_eq!(hit, copied);
    assert_eq!(hit.distance, 5.0);
    assert_ne!(hit, PhysicsHit3D { distance: 6.0, ..hit });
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
