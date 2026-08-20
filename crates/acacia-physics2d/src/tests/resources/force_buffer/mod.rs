use super::*;

#[test]
fn empty_by_default() {
    let buf = ForceBuffer2D::new();
    assert!(buf.is_empty());
}

#[test]
fn add_force_via_mode_dispatch() {
    let mut buf = ForceBuffer2D::new();
    let e = Entity::new(1, 1);
    buf.add(e, Vec2::new(1.0, 0.0), ForceMode2D::Force);
    buf.add(e, Vec2::new(2.0, 0.0), ForceMode2D::Impulse);
    let entries = buf.drain();
    assert_eq!(entries.len(), 2);
    assert!(matches!(&entries[0], ForceEntry2D::Force { .. }));
    assert!(matches!(&entries[1], ForceEntry2D::Impulse { .. }));
}

#[test]
fn entity_extractor() {
    let e = Entity::new(7, 1);
    let entry = ForceEntry2D::Torque {
        entity: e,
        torque: 1.0,
    };
    assert_eq!(entry.entity(), e);
}

#[test]
fn drain_clears() {
    let mut buf = ForceBuffer2D::new();
    buf.entries.reserve(4);
    let capacity = buf.entries.capacity();
    buf.add_force(Entity::new(1, 1), Vec2::ZERO);
    buf.drain();
    assert!(buf.is_empty());
    assert_eq!(buf.entries.capacity(), capacity);
}

#[test]
fn drain_entries_reuses_internal_capacity() {
    let mut buf = ForceBuffer2D::new();
    buf.entries.reserve(4);
    let capacity = buf.entries.capacity();
    let e = Entity::new(1, 1);
    buf.add_force(e, Vec2::X);
    buf.add_impulse(e, Vec2::Y);

    let entries: Vec<_> = buf.drain_entries().collect();

    assert_eq!(entries.len(), 2);
    assert!(buf.is_empty());
    assert_eq!(buf.entries.capacity(), capacity);
}
