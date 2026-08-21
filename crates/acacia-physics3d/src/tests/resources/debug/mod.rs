use super::*;

#[test]
fn flags_combine() {
    let flags = PhysicsDebugFlags3D::COLLIDER_SHAPES | PhysicsDebugFlags3D::CONTACT_POINTS;
    assert!(flags.contains(PhysicsDebugFlags3D::COLLIDER_SHAPES));
    assert!(flags.contains(PhysicsDebugFlags3D::CONTACT_POINTS));
    assert!(!flags.contains(PhysicsDebugFlags3D::JOINT_ANCHORS));
}

#[test]
fn flags_intersect() {
    let a = PhysicsDebugFlags3D::COLLIDER_SHAPES | PhysicsDebugFlags3D::CONTACT_POINTS;
    let b = PhysicsDebugFlags3D::CONTACT_POINTS | PhysicsDebugFlags3D::JOINT_ANCHORS;
    let intersection = a & b;
    assert!(intersection.contains(PhysicsDebugFlags3D::CONTACT_POINTS));
    assert!(!intersection.contains(PhysicsDebugFlags3D::COLLIDER_SHAPES));
    assert!(!intersection.contains(PhysicsDebugFlags3D::JOINT_ANCHORS));
}

#[test]
fn flags_contains() {
    let flags = PhysicsDebugFlags3D::all();
    assert!(flags.contains(PhysicsDebugFlags3D::COLLIDER_SHAPES));
    assert!(flags.contains(PhysicsDebugFlags3D::CHARACTER_SHAPE));
    assert!(flags.contains(PhysicsDebugFlags3D::VELOCITY_VECTORS));
}

#[test]
fn flags_from_bits_truncate() {
    let flags = PhysicsDebugFlags3D::from_bits_truncate(0b11);
    assert!(flags.contains(PhysicsDebugFlags3D::COLLIDER_SHAPES));
    assert!(flags.contains(PhysicsDebugFlags3D::COLLIDER_AABBS));
    assert!(!flags.contains(PhysicsDebugFlags3D::CONTACT_POINTS));
}

#[test]
fn buffer_push_and_drain() {
    let mut buffer = DebugDrawBuffer3D::new();
    buffer.commands.reserve(4);
    let capacity = buffer.commands.capacity();
    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);

    buffer.push(DebugDrawCommand3D::Line {
        start: Vec3::ZERO,
        end: Vec3::ONE,
        color: [1.0, 0.0, 0.0, 1.0],
    });
    buffer.push(DebugDrawCommand3D::WireSphere {
        center: Vec3::ZERO,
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
    let mut buffer = DebugDrawBuffer3D::new();
    let commands = buffer.drain();
    assert!(commands.is_empty());
}

#[test]
fn config_defaults() {
    let config = PhysicsDebugConfig3D::default();
    assert!(!config.enabled);
    assert_eq!(config.flags, PhysicsDebugFlags3D::COLLIDER_SHAPES);
}
