use super::*;
use acacia_core::engine::EntityBits;
use alloc::vec;
use alloc::vec::Vec;
use glam::Vec3;

#[test]
fn sealed_resets_iter_yields_all_committed_destinations_until_frame_ends() {
    let mut world = World::new();
    let first = world.spawn();
    let second = world.spawn();
    let first_pose = Mat4::from_translation(Vec3::new(3.0, 4.0, 5.0));
    let second_pose = Mat4::from_translation(Vec3::new(-1.0, 2.0, 0.5));

    let mut resets = TransformMotionResets::default();
    resets.pending.insert(first, first_pose);
    resets.pending.insert(second, second_pose);
    world.insert_resource(resets);

    // Before sealing, the current frame snapshot is empty.
    assert!(world.resource::<TransformMotionResets>().iter().next().is_none());

    world.begin_transform_motion_frame();
    let mut observed: Vec<(Entity, Mat4)> = world.resource::<TransformMotionResets>().iter().collect();
    observed.sort_by_key(|(entity, _)| entity.index());
    let mut expected = vec![(first, first_pose), (second, second_pose)];
    expected.sort_by_key(|(entity, _)| entity.index());
    assert_eq!(observed, expected);
    assert_eq!(world.resource::<TransformMotionResets>().get(first), Some(first_pose));
    assert_eq!(world.resource::<TransformMotionResets>().get(second), Some(second_pose));

    world.end_transform_motion_frame();
    assert!(world.resource::<TransformMotionResets>().iter().next().is_none());
}
