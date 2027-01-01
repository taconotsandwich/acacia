use super::*;

#[test]
fn flags_combine() {
    let flags = PhysicsDebugFlags::COLLIDER_SHAPES | PhysicsDebugFlags::CONTACT_POINTS;
    assert!(flags.contains(PhysicsDebugFlags::COLLIDER_SHAPES));
    assert!(flags.contains(PhysicsDebugFlags::CONTACT_POINTS));
    assert!(!flags.contains(PhysicsDebugFlags::JOINT_ANCHORS));
}

#[test]
fn flags_intersect() {
    let a = PhysicsDebugFlags::COLLIDER_SHAPES | PhysicsDebugFlags::CONTACT_POINTS;
    let b = PhysicsDebugFlags::CONTACT_POINTS | PhysicsDebugFlags::JOINT_ANCHORS;
    let intersection = a & b;
    assert!(intersection.contains(PhysicsDebugFlags::CONTACT_POINTS));
    assert!(!intersection.contains(PhysicsDebugFlags::COLLIDER_SHAPES));
    assert!(!intersection.contains(PhysicsDebugFlags::JOINT_ANCHORS));
}

#[test]
fn flags_contains() {
    let flags = PhysicsDebugFlags::all();
    assert!(flags.contains(PhysicsDebugFlags::COLLIDER_SHAPES));
    assert!(flags.contains(PhysicsDebugFlags::CHARACTER_SHAPE));
    assert!(flags.contains(PhysicsDebugFlags::VELOCITY_VECTORS));
}

#[test]
fn flags_from_bits_truncate() {
    let flags = PhysicsDebugFlags::from_bits_truncate(0b11);
    assert!(flags.contains(PhysicsDebugFlags::COLLIDER_SHAPES));
    assert!(flags.contains(PhysicsDebugFlags::COLLIDER_BOUNDS));
    assert!(!flags.contains(PhysicsDebugFlags::CONTACT_POINTS));
}

#[test]
fn buffer_push_and_drain() {
    let mut buffer = DebugDrawBuffer::new();
    buffer.commands.reserve(4);
    let capacity = buffer.commands.capacity();
    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);

    buffer.push(DebugDrawCommand::Line {
        start: Vector3::ZERO,
        end: Vector3::ONE,
        color: [1.0, 0.0, 0.0, 1.0],
    });
    buffer.push(DebugDrawCommand::WireSphere {
        center: Vector3::ZERO,
        radius: 1.0,
        color: [0.0, 1.0, 0.0, 1.0],
    });

    assert!(!buffer.is_empty());
    assert_eq!(buffer.len(), 2);

    let commands = buffer.drain();
    assert_eq!(commands.len(), 2);
    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);
    assert_eq!(buffer.commands.capacity(), capacity);
}

#[test]
fn buffer_drain_returns_empty_when_empty() {
    let mut buffer = DebugDrawBuffer::new();
    let commands = buffer.drain();
    assert!(commands.is_empty());
}

#[test]
fn config_defaults() {
    let config = PhysicsDebugConfig::default();
    assert!(!config.enabled);
    assert_eq!(config.flags, PhysicsDebugFlags::COLLIDER_SHAPES);
}
