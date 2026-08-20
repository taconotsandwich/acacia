use super::*;

#[test]
fn varint_len_matches_postcard_at_boundaries() {
    let mut unsigned_values = vec![0, u64::MAX];
    for shift in (7..64).step_by(7) {
        let boundary = 1_u64 << shift;
        unsigned_values.extend([boundary - 1, boundary, boundary + 1]);
    }
    for value in unsigned_values {
        assert_eq!(
            varint_len(value),
            postcard::to_allocvec(&value).unwrap().len()
        );
    }

    let mut signed_values = vec![i64::MIN, -1, 0, 1, i64::MAX];
    for shift in (7..64).step_by(7) {
        let boundary = 1_i64 << (shift - 1);
        signed_values.extend([boundary - 1, boundary, -boundary, -boundary - 1]);
    }
    for value in signed_values {
        let zigzagged = ((value as u64) << 1) ^ ((value >> 63) as u64);
        assert_eq!(
            varint_len(zigzagged),
            postcard::to_allocvec(&value).unwrap().len()
        );
    }
}

#[test]
fn replicated_type_id_is_deterministic() {
    let a = ReplicatedTypeId::from_path("acacia_net::tests", "Health");
    let b = ReplicatedTypeId::from_path("acacia_net::tests", "Health");
    assert_eq!(a, b);
    let c = ReplicatedTypeId::from_path("acacia_net::tests", "Other");
    assert_ne!(a, c);
}

#[test]
fn replication_message_is_a_net_message() {
    // Sanity: ensure NetMessage impls compile + the wire id is stable.
    assert_ne!(ReplicationMessage::type_id().raw(), 0);
    assert_ne!(ReplicationAck::type_id().raw(), 0);
    assert_ne!(
        ReplicationMessage::type_id().raw(),
        ReplicationAck::type_id().raw()
    );
    assert_eq!(
        ReplicationMessage::type_id(),
        crate::MessageTypeId::from_path("acacia_net::replication::wire", "ReplicationMessage",)
    );
}

#[test]
fn component_removal_round_trips_in_v1_message() {
    let message = ReplicationMessage {
        tick: 9,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: vec![ComponentRemoval {
            entity: NetworkEntityId::new(7).unwrap(),
            type_id: 0x1234,
        }],
        entries: Vec::new(),
    };

    let bytes = crate::core::codec::encode_bounded_str(&message).unwrap();
    let decoded: ReplicationMessage = crate::core::codec::decode_bounded_str(&bytes).unwrap();

    assert_eq!(decoded, message);
}

#[test]
fn network_entity_id_rejects_zero_on_the_wire() {
    let bytes = [0x00];
    assert!(crate::core::codec::decode_bounded_str::<NetworkEntityId>(&bytes).is_err());
}

#[test]
fn encoded_size_estimator_matches_wire_payload() {
    let first = NetworkEntityId::new(1).unwrap();
    let second = NetworkEntityId::new(3).unwrap();
    let removed = NetworkEntityId::new(6).unwrap();
    let message = ReplicationMessage {
        tick: 7,
        spawns: vec![first],
        despawns: vec![removed],
        removals: vec![ComponentRemoval {
            entity: second,
            type_id: 3,
        }],
        entries: vec![
            DeltaEntry {
                entity: first,
                type_id: 2,
                full: true,
                payload: vec![],
            },
            DeltaEntry {
                entity: second,
                type_id: 4,
                full: false,
                payload: vec![5; 257],
            },
        ],
    };
    let encoded = crate::core::codec::encode_bounded_str(&message).unwrap();

    assert_eq!(message.encoded_payload_len(), encoded.len());
    assert_eq!(
        message.encoded_frame_len(),
        crate::core::codec::FRAME_HEADER_BYTES + encoded.len()
    );
    assert_eq!(
        ReplicationMessage::single_entry_frame_len(
            message.tick,
            message.entries[1].entity,
            message.entries[1].type_id,
            message.entries[1].payload.len(),
        ),
        ReplicationMessage {
            tick: message.tick,
            spawns: Vec::new(),
            despawns: Vec::new(),
            removals: Vec::new(),
            entries: vec![message.entries[1].clone()],
        }
        .encoded_frame_len()
    );
}
