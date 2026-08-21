use super::*;
use glam::{Mat4, Quat, Vec3};

fn make_test_skeleton() -> Skeleton {
    let rest_pose = vec![
        BoneTransform {
            translation: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
        BoneTransform {
            translation: Vec3::new(0.0, 0.5, 0.0),
            rotation: Quat::from_rotation_z(0.1),
            scale: Vec3::ONE,
        },
        BoneTransform {
            translation: Vec3::new(0.0, 0.3, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::splat(0.9),
        },
    ];
    Skeleton::new(
        vec!["Root".into(), "Spine".into(), "Head".into()],
        vec![-1, 0, 1],
        rest_pose,
        vec![Mat4::IDENTITY; 3],
    )
}

#[test]
fn test_pose_buffer_new() {
    let buf = PoseBuffer::new(5);
    assert_eq!(buf.transforms.len(), 5);
    assert_eq!(buf.bone_count(), 5);
    for t in &buf.transforms {
        assert_eq!(t.translation, Vec3::ZERO);
        assert_eq!(t.rotation, Quat::IDENTITY);
        assert_eq!(t.scale, Vec3::ONE);
    }
}

#[test]
fn test_pose_buffer_from_rest_pose() {
    let skel = make_test_skeleton();
    let buf = PoseBuffer::from_rest_pose(&skel);
    assert_eq!(buf.bone_count(), 3);
    assert_eq!(buf.transforms, skel.rest_pose);
}

#[test]
fn test_bone_mask_defaults() {
    let full = BoneMask::new(4);
    assert_eq!(full.weights.len(), 4);
    assert!(full.weights.iter().all(|&w| w == 1.0));

    let empty = BoneMask::new_empty(4);
    assert_eq!(empty.weights.len(), 4);
    assert!(empty.weights.iter().all(|&w| w == 0.0));
}

#[test]
fn test_pose_arena_slot_access() {
    let mut arena = PoseArena::new(3, 4);
    assert_eq!(arena.slot(0).bone_count(), 4);
    assert_eq!(arena.slot(1).bone_count(), 4);
    assert_eq!(arena.slot(2).bone_count(), 4);

    // Write to slot 1 and verify it doesn't affect slot 0.
    arena.slot_mut(1).transforms[0].translation = Vec3::new(1.0, 2.0, 3.0);
    assert_eq!(arena.slot(0).transforms[0].translation, Vec3::ZERO);
    assert_eq!(
        arena.slot(1).transforms[0].translation,
        Vec3::new(1.0, 2.0, 3.0)
    );
}

#[test]
fn test_pose_arena_reset() {
    let mut arena = PoseArena::new(2, 4);

    // Modify a slot to verify reset clears it.
    arena.slot_mut(0).transforms[0].translation = Vec3::new(99.0, 0.0, 0.0);

    // Reset with a different bone count.
    arena.reset(6);
    assert_eq!(arena.bone_count, 6);
    assert_eq!(arena.slot(0).bone_count(), 6);
    assert_eq!(arena.slot(1).bone_count(), 6);

    // All transforms should be identity after reset.
    for slot_idx in 0..2u8 {
        for t in &arena.slot(slot_idx).transforms {
            assert_eq!(t.translation, Vec3::ZERO);
            assert_eq!(t.rotation, Quat::IDENTITY);
            assert_eq!(t.scale, Vec3::ONE);
        }
    }
}
