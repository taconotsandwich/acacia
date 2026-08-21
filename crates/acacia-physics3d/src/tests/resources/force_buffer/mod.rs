use super::*;

#[test]
fn force_buffer_empty_by_default() {
    let buffer = ForceBuffer3D::new();
    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);
}

#[test]
fn add_force_entries() {
    let mut buffer = ForceBuffer3D::new();
    let e = Entity::new(1, 1);
    buffer.add_force(e, Vec3::new(0.0, 10.0, 0.0));
    buffer.add_impulse(e, Vec3::X);
    buffer.add_torque(e, Vec3::Z);
    assert_eq!(buffer.len(), 3);
}

#[test]
fn drain_clears_buffer() {
    let mut buffer = ForceBuffer3D::new();
    buffer.entries.reserve(4);
    let capacity = buffer.entries.capacity();
    let e = Entity::new(1, 1);
    buffer.add_force(e, Vec3::Y);
    let entries = buffer.drain();
    assert_eq!(entries.len(), 1);
    assert!(buffer.is_empty());
    assert_eq!(buffer.entries.capacity(), capacity);
}

#[test]
fn drain_entries_reuses_internal_capacity() {
    let mut buffer = ForceBuffer3D::new();
    buffer.entries.reserve(4);
    let capacity = buffer.entries.capacity();
    let e = Entity::new(1, 1);
    buffer.add_force(e, Vec3::Y);
    buffer.add_impulse(e, Vec3::X);

    let drained: Vec<_> = buffer.drain_entries().collect();

    assert_eq!(drained.len(), 2);
    assert!(buffer.is_empty());
    assert_eq!(buffer.entries.capacity(), capacity);
}

#[test]
fn force_at_point() {
    let mut buffer = ForceBuffer3D::new();
    let e = Entity::new(1, 1);
    buffer.add_force_at_point(e, Vec3::new(0.0, 10.0, 0.0), Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(buffer.len(), 1);
    let entries = buffer.drain();
    assert!(matches!(&entries[0], ForceEntry3D::ForceAtPoint { .. }));
}

#[test]
fn impulse_at_point() {
    let mut buffer = ForceBuffer3D::new();
    let e = Entity::new(1, 1);
    buffer.add_impulse_at_point(e, Vec3::new(5.0, 0.0, 0.0), Vec3::ZERO);
    let entries = buffer.drain();
    assert!(matches!(&entries[0], ForceEntry3D::ImpulseAtPoint { .. }));
}

#[test]
fn torque_impulse() {
    let mut buffer = ForceBuffer3D::new();
    let e = Entity::new(1, 1);
    buffer.add_torque_impulse(e, Vec3::new(0.0, 1.0, 0.0));
    let entries = buffer.drain();
    assert!(matches!(&entries[0], ForceEntry3D::TorqueImpulse { .. }));
}
