use crate::{TransformTeleportError, World};
use alloc::string::ToString;

#[test]
fn teleport_validation_reports_dead_entities_and_sealed_frames() {
    let mut world = World::new();
    let live = world.spawn();
    let dead = world.spawn();
    world.despawn(dead);
    assert_eq!(world.validate_transform_motion_write(live), Ok(()));
    let dead_error = world.validate_transform_motion_write(dead).unwrap_err();
    assert_eq!(dead_error, TransformTeleportError::EntityDead);
    assert_eq!(dead_error.message(), "entity is not alive");
    assert_eq!(dead_error.to_string(), "entity is not alive");

    world.begin_transform_motion_frame();
    let sealed_error = world.validate_transform_motion_write(live).unwrap_err();
    assert_eq!(sealed_error, TransformTeleportError::RenderSnapshotInUse);
    let message = "render motion snapshot is in use; retry before the next render preparation";
    assert_eq!(sealed_error.message(), message);
    assert_eq!(sealed_error.to_string(), message);
    assert_eq!(world.validate_transform_motion_write(dead), Err(dead_error));

    world.end_transform_motion_frame();
    assert_eq!(world.validate_transform_motion_write(live), Ok(()));
}
