use super::*;

#[test]
fn motion_buffer_empty_by_default() {
    let buffer = CharacterMotionBuffer2D::new();
    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);
}

#[test]
fn add_motion_entries() {
    let mut buffer = CharacterMotionBuffer2D::new();
    let e = Entity::new(1, 1);
    buffer.add_motion(e, Vec2::new(1.0, 0.0));
    buffer.add_motion(e, Vec2::Y);
    assert_eq!(buffer.len(), 2);
}

#[test]
fn aggregate_character_motions_reuses_scratch_map() {
    let mut buffer = CharacterMotionBuffer2D::new();
    let first = Entity::new(1, 1);
    let second = Entity::new(2, 1);
    buffer.add_motion(first, Vec2::X);
    buffer.add_motion(first, Vec2::Y);
    buffer.add_motion(second, Vec2::NEG_X);

    aggregate_character_motions_2d(&mut buffer);
    let motions_capacity = buffer.motions.capacity();
    let map_capacity = buffer.motion_map.capacity();
    assert!(buffer.motions.is_empty());
    assert!(motions_capacity >= 3);
    assert!(map_capacity >= 2);
    assert_eq!(buffer.motion_map.get(&first), Some(&(Vec2::X + Vec2::Y)));
    assert_eq!(buffer.motion_map.get(&second), Some(&Vec2::NEG_X));

    buffer.motion_map.clear();
    buffer.add_motion(first, Vec2::NEG_Y);
    buffer.add_motion(second, Vec2::X);
    aggregate_character_motions_2d(&mut buffer);
    assert_eq!(buffer.motions.capacity(), motions_capacity);
    assert_eq!(buffer.motion_map.capacity(), map_capacity);
    assert_eq!(buffer.motion_map.get(&first), Some(&Vec2::NEG_Y));
    assert_eq!(buffer.motion_map.get(&second), Some(&Vec2::X));
}

#[test]
fn drain_clears_buffer() {
    let mut buffer = CharacterMotionBuffer2D::new();
    buffer.motions.reserve(4);
    let capacity = buffer.motions.capacity();
    let e = Entity::new(1, 1);
    buffer.add_motion(e, Vec2::X);
    let entries = buffer.drain();
    assert_eq!(entries.len(), 1);
    assert!(buffer.is_empty());
    assert_eq!(buffer.motions.capacity(), capacity);
}

#[test]
fn collision_flags_below_set_correctly() {
    let mut flags = CollisionFlags2D::NONE;
    flags |= CollisionFlags2D::BELOW;
    assert!(flags.contains(CollisionFlags2D::BELOW));
}

#[test]
fn shape_to_query_capsule() {
    let shape = CharacterShape2D::Capsule {
        half_height: 0.5,
        radius: 0.3,
    };
    let query = shape_to_query(&shape);
    assert!(matches!(
        query,
        QueryShape2D::Capsule { half_height, radius }
            if (half_height - 0.5).abs() < 1e-6 && (radius - 0.3).abs() < 1e-6
    ));
}

#[test]
fn shape_to_query_box() {
    let shape = CharacterShape2D::Box {
        half_extents: Vec2::ONE,
    };
    let query = shape_to_query(&shape);
    assert!(matches!(query, QueryShape2D::Box { half_extents } if half_extents == Vec2::ONE));
}
