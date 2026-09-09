use super::*;
use crate::replication::schema::{SchemaGeneration, ScriptReplicationSchema, ScriptSchemaRow};

fn id(value: u64) -> NetworkEntityId {
    NetworkEntityId::new(value).unwrap()
}

#[test]
fn every_message_kind_round_trips_exactly() {
    let schema = ScriptReplicationSchema::try_new(
        vec![ScriptSchemaRow::new(10, 20, 30)],
        acacia_scripting_core::ReferenceSchemaDigest::new(1),
    )
    .unwrap();
    let messages = [
        EcsIrMessage::SchemaOffer(ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema)),
        EcsIrMessage::SchemaAccept(ScriptSchemaAccept::new(
            SchemaGeneration::INITIAL,
            schema.digest(),
        )),
        EcsIrMessage::Snapshot(
            EcsIrSnapshotBatch::new(
                NonZeroU64::new(1).unwrap(),
                vec![id(1)],
                vec![id(2)],
                vec![EcsIrScriptKey::new(id(3), 10).unwrap()],
                vec![b"script".to_vec()],
            )
            .unwrap(),
        ),
        EcsIrMessage::Ack(EcsIrAck::new(NonZeroU64::new(7).unwrap())),
        EcsIrMessage::InitialStateComplete(None),
        EcsIrMessage::InitialStateComplete(Some(NonZeroU64::MAX)),
        EcsIrMessage::InitialStateReady(None),
        EcsIrMessage::InitialStateReady(Some(NonZeroU64::MAX)),
    ];

    for message in messages {
        let bytes = encode_ecs_ir_message(&message).unwrap();
        assert_eq!(decode_ecs_ir_message(&bytes).unwrap(), message);
    }
}

#[test]
fn structural_identities_are_sorted_unique_and_disjoint() {
    assert!(matches!(
        EcsIrSnapshotBatch::new(
            NonZeroU64::MIN,
            vec![id(2), id(1)],
            Vec::new(),
            Vec::new(),
            vec![vec![1]],
        ),
        Err(EcsIrWireError::UnsortedStructuralIdentity { .. })
    ));
    assert_eq!(
        EcsIrSnapshotBatch::new(
            NonZeroU64::MIN,
            vec![id(1)],
            vec![id(1)],
            Vec::new(),
            vec![vec![1]],
        ),
        Err(EcsIrWireError::ConflictingStructuralIdentity)
    );
    assert_eq!(
        EcsIrSnapshotBatch::new(
            NonZeroU64::MIN,
            Vec::new(),
            vec![id(1)],
            vec![EcsIrScriptKey::new(id(1), 10).unwrap()],
            Vec::new(),
        ),
        Err(EcsIrWireError::RedundantScriptRemoval)
    );
}

#[test]
fn decoder_rejects_zero_sequence_and_trailing_data() {
    let mut ack =
        encode_ecs_ir_message(&EcsIrMessage::Ack(EcsIrAck::new(NonZeroU64::MIN))).unwrap();
    ack[HEADER_BYTES..HEADER_BYTES + 8].fill(0);
    assert_eq!(
        decode_ecs_ir_message(&ack),
        Err(EcsIrWireError::ZeroSequence)
    );

    let mut valid =
        encode_ecs_ir_message(&EcsIrMessage::Ack(EcsIrAck::new(NonZeroU64::MIN))).unwrap();
    valid.push(0);
    assert_eq!(
        decode_ecs_ir_message(&valid),
        Err(EcsIrWireError::TrailingBytes)
    );
}

#[test]
fn decoder_rejects_tampered_schema_and_oversized_lengths() {
    let schema = ScriptReplicationSchema::try_new(
        vec![ScriptSchemaRow::new(10, 20, 30)],
        acacia_scripting_core::ReferenceSchemaDigest::new(1),
    )
    .unwrap();
    let schema_offer = ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema);
    let digest_offset = HEADER_BYTES
        + postcard::to_allocvec(&schema_offer.generation())
            .unwrap()
            .len();
    let mut offer = encode_ecs_ir_message(&EcsIrMessage::SchemaOffer(schema_offer)).unwrap();
    offer[digest_offset] ^= 1;
    assert!(matches!(
        decode_ecs_ir_message(&offer),
        Err(EcsIrWireError::InvalidSchema(_))
    ));

    let schema_offer = ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema);
    let reference_digest_offset = HEADER_BYTES
        + postcard::to_allocvec(&schema_offer.generation())
            .unwrap()
            .len()
        + postcard::to_allocvec(&schema_offer.digest()).unwrap().len();
    let mut reference_digest =
        encode_ecs_ir_message(&EcsIrMessage::SchemaOffer(schema_offer)).unwrap();
    reference_digest[reference_digest_offset] ^= 1;
    assert!(matches!(
        decode_ecs_ir_message(&reference_digest),
        Err(EcsIrWireError::InvalidSchema(_))
    ));

    let mut snapshot = Vec::from(&b"ACIR\x04\x03\0\0"[..]);
    snapshot.extend_from_slice(&1_u64.to_le_bytes());
    snapshot.extend_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        decode_ecs_ir_message(&snapshot),
        Err(EcsIrWireError::StructuralLimit)
    );

    let mut script = Vec::from(&b"ACIR\x04\x03\0\0"[..]);
    script.extend_from_slice(&1_u64.to_le_bytes());
    script.extend_from_slice(&0_u32.to_le_bytes());
    script.extend_from_slice(&0_u32.to_le_bytes());
    script.extend_from_slice(&0_u32.to_le_bytes());
    script.extend_from_slice(&1_u32.to_le_bytes());
    script.extend_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        decode_ecs_ir_message(&script),
        Err(EcsIrWireError::PayloadLimit)
    );
}

#[test]
fn ownership_round_trips_full_width_ids_and_rejects_invalid_structure() {
    use crate::core::net::ConnectionId;
    let owner = EcsIrEntityOwner::new(id(u64::MAX), Some(ConnectionId(u64::MAX))).unwrap();
    let batch =
        EcsIrSnapshotBatch::new(NonZeroU64::MIN, vec![id(u64::MAX)], vec![], vec![], vec![])
            .unwrap()
            .with_owners(vec![owner])
            .unwrap();
    let message = EcsIrMessage::Snapshot(batch.clone());
    let bytes = encode_ecs_ir_message(&message).unwrap();
    assert_eq!(decode_ecs_ir_message(&bytes).unwrap(), message);
    for length in bytes.len() - 16..bytes.len() {
        assert!(decode_ecs_ir_message(&bytes[..length]).is_err());
    }
    let mut old_version = bytes;
    old_version[4] = 1;
    assert_eq!(
        decode_ecs_ir_message(&old_version),
        Err(EcsIrWireError::UnsupportedVersion(1))
    );
    assert!(batch.with_owners(vec![owner, owner]).is_err());
    assert!(EcsIrEntityOwner::new(id(1), Some(ConnectionId(0))).is_err());
    assert_eq!(
        EcsIrSnapshotBatch::new(NonZeroU64::MIN, vec![], vec![id(u64::MAX)], vec![], vec![])
            .unwrap()
            .with_owners(vec![owner]),
        Err(EcsIrWireError::OwnerForDespawn)
    );
}

#[test]
fn node_metadata_requires_a_spawn_and_valid_dimension() {
    let node = EcsIrNode {
        entity: id(u64::MAX),
        dimension: acacia_node::NodeDimension::D2,
    };
    let batch = EcsIrSnapshotBatch::new(NonZeroU64::MIN, vec![node.entity], vec![], vec![], vec![])
        .unwrap()
        .with_nodes(vec![node])
        .unwrap();
    let message = EcsIrMessage::Snapshot(batch.clone());
    let mut bytes = encode_ecs_ir_message(&message).unwrap();
    assert_eq!(decode_ecs_ir_message(&bytes).unwrap(), message);
    for length in bytes.len() - 9..bytes.len() {
        assert!(decode_ecs_ir_message(&bytes[..length]).is_err());
    }
    *bytes.last_mut().unwrap() = 255;
    assert_eq!(
        decode_ecs_ir_message(&bytes),
        Err(EcsIrWireError::InvalidNodeDimension)
    );
    assert!(batch.with_nodes(vec![node, node]).is_err());
    let empty = EcsIrSnapshotBatch::new(NonZeroU64::MIN, vec![], vec![], vec![], vec![]).unwrap();
    assert_eq!(
        empty.with_nodes(vec![node]),
        Err(EcsIrWireError::NodeWithoutSpawn)
    );
}
