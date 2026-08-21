use super::*;

#[test]
fn message_type_id_from_path_is_deterministic() {
    let a = MessageTypeId::from_path("foo::bar", "Baz");
    let b = MessageTypeId::from_path("foo::bar", "Baz");
    assert_eq!(a, b);
    // Different inputs produce different ids.
    let c = MessageTypeId::from_path("foo::bar", "Other");
    assert_ne!(a, c);
    let d = MessageTypeId::from_path("foo::qux", "Baz");
    assert_ne!(a, d);
}

#[test]
fn message_type_id_snapshot_locked_value() {
    // Locked snapshot: this exact input must always produce this exact
    // output. If the hash combiner ever changes, this fires.
    let id = MessageTypeId::from_path("acacia_net::core::message", "SnapshotProbe");
    // Computed from xxh3_64("acacia_net::core::message::SnapshotProbe").
    assert_eq!(id.0, 0x7b449b1ab6e5c385_u64);
}
