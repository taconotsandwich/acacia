use super::*;

#[test]
fn motion_buffer_empty_by_default() {
    let buffer = CharacterMotionBuffer3D::new();
    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);
}

#[test]
fn add_motion_entries() {
    let mut buffer = CharacterMotionBuffer3D::new();
    let e = Entity::new(1, 1);
    buffer.add_motion(e, Vec3::new(1.0, 0.0, 0.0));
    buffer.add_motion(e, Vec3::Y);
    assert_eq!(buffer.len(), 2);
}

#[test]
fn aggregate_character_motions_reuses_scratch_map() {
    let mut buffer = CharacterMotionBuffer3D::new();
    let first = Entity::new(1, 1);
    let second = Entity::new(2, 1);
    buffer.add_motion(first, Vec3::X);
    buffer.add_motion(first, Vec3::Y);
    buffer.add_motion(second, Vec3::Z);

    aggregate_character_motions(&mut buffer);
    let capacity = buffer.motion_map.capacity();
    assert!(buffer.motions.is_empty());
    assert!(capacity >= 2);
    assert_eq!(buffer.motion_map.get(&first), Some(&(Vec3::X + Vec3::Y)));
    assert_eq!(buffer.motion_map.get(&second), Some(&Vec3::Z));

    buffer.motion_map.clear();
    buffer.add_motion(first, Vec3::NEG_X);
    buffer.add_motion(second, Vec3::NEG_Z);
    aggregate_character_motions(&mut buffer);
    assert_eq!(buffer.motion_map.capacity(), capacity);
    assert_eq!(buffer.motion_map.get(&first), Some(&Vec3::NEG_X));
    assert_eq!(buffer.motion_map.get(&second), Some(&Vec3::NEG_Z));
}

#[test]
fn drain_clears_buffer() {
    let mut buffer = CharacterMotionBuffer3D::new();
    buffer.motions.reserve(4);
    let capacity = buffer.motions.capacity();
    let e = Entity::new(1, 1);
    buffer.add_motion(e, Vec3::X);
    let entries = buffer.drain();
    assert_eq!(entries.len(), 1);
    assert!(buffer.is_empty());
    assert_eq!(buffer.motions.capacity(), capacity);
}

#[test]
fn collision_flags_below_set_correctly() {
    let mut flags = CollisionFlags3D::NONE;
    flags |= CollisionFlags3D::BELOW;
    assert!(flags.contains(CollisionFlags3D::BELOW));
}

#[test]
fn shape_to_query_capsule() {
    let shape = CharacterShape3D::Capsule {
        half_height: 0.5,
        radius: 0.3,
    };
    let query = shape_to_query(&shape);
    assert!(matches!(
        query,
        QueryShape3D::Capsule {
            half_height,
            radius
        } if (half_height - 0.5).abs() < 1e-6 && (radius - 0.3).abs() < 1e-6
    ));
}

#[test]
fn shape_to_query_box() {
    let shape = CharacterShape3D::Box {
        half_extents: Vec3::ONE,
    };
    let query = shape_to_query(&shape);
    assert!(matches!(query, QueryShape3D::Box { half_extents } if half_extents == Vec3::ONE));
}
