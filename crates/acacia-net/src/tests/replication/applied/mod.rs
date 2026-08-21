use super::*;

#[test]
fn drain_preserves_message_capacity() {
    let mut applied = ReplicationApplied::new();
    applied.messages.reserve(4);
    let capacity = applied.messages.capacity();

    applied.push(AppliedMessage {
        from: crate::core::net::ConnectionId(1),
        channel: crate::core::channel::ChannelKind::ReliableOrdered,
        message: ReplicationMessage {
            tick: 1,
            spawns: Vec::new(),
            despawns: Vec::new(),
            removals: Vec::new(),
            entries: Vec::new(),
        },
    });
    let drained = applied.drain();

    assert_eq!(drained.len(), 1);
    assert!(applied.messages.is_empty());
    assert_eq!(applied.messages.capacity(), capacity);
}
