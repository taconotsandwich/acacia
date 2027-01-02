use super::*;
use crate::core::net_serializable::NetWriter;
use crate::replication::schema::{SchemaGeneration, ScriptReplicationSchema, ScriptSchemaRow};
use acacia_core::{Quaternion, Vector2, Vector3};

fn id(value: u64) -> NetworkEntityId {
    NetworkEntityId::new(value).unwrap()
}

#[test]
fn every_message_kind_round_trips_exactly() {
    let schema = ScriptReplicationSchema::try_new(
        vec![ScriptSchemaRow::new(10, 20, 30)],
        acacia_script_fields::ReferenceSchemaDigest::new(1),
    )
    .unwrap();
    let messages = [
        ReplicationMessage::SchemaOffer(ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema)),
        ReplicationMessage::SchemaAccept(ScriptSchemaAccept::new(SchemaGeneration::INITIAL, schema.digest())),
        ReplicationMessage::Snapshot(
            SnapshotBatch::new(
                NonZeroU64::new(1).unwrap(),
                Default::default(),
                vec![id(1)],
                vec![id(2)],
                vec![NetworkScriptKey::new(id(3), 10).unwrap()],
                vec![b"script".to_vec()],
            )
            .unwrap(),
        ),
        ReplicationMessage::Ack(ReplicationAck::new(NonZeroU64::new(7).unwrap())),
        ReplicationMessage::InitialStateComplete(None),
        ReplicationMessage::InitialStateComplete(Some(NonZeroU64::MAX)),
        ReplicationMessage::InitialStateReady(None),
        ReplicationMessage::InitialStateReady(Some(NonZeroU64::MAX)),
    ];

    for message in messages {
        let bytes = encode_replication_message(&message).unwrap();
        assert_eq!(decode_replication_message(&bytes).unwrap(), message);
    }
}

#[test]
fn structural_identities_are_sorted_unique_and_disjoint() {
    assert!(matches!(
        SnapshotBatch::new(
            NonZeroU64::MIN,
            Default::default(),
            vec![id(2), id(1)],
            Vec::new(),
            Vec::new(),
            vec![vec![1]],
        ),
        Err(ReplicationWireError::UnsortedStructuralIdentity { .. })
    ));
    assert_eq!(
        SnapshotBatch::new(
            NonZeroU64::MIN,
            Default::default(),
            vec![id(1)],
            vec![id(1)],
            Vec::new(),
            vec![vec![1]],
        ),
        Err(ReplicationWireError::ConflictingStructuralIdentity)
    );
    assert_eq!(
        SnapshotBatch::new(
            NonZeroU64::MIN,
            Default::default(),
            Vec::new(),
            vec![id(1)],
            vec![NetworkScriptKey::new(id(1), 10).unwrap()],
            Vec::new(),
        ),
        Err(ReplicationWireError::RedundantScriptRemoval)
    );
}

#[test]
fn decoder_rejects_zero_sequence_and_trailing_data() {
    let mut ack = encode_replication_message(&ReplicationMessage::Ack(ReplicationAck::new(NonZeroU64::MIN))).unwrap();
    ack[HEADER_BYTES..HEADER_BYTES + 8].fill(0);
    assert_eq!(
        decode_replication_message(&ack),
        Err(ReplicationWireError::ZeroSequence)
    );

    let mut valid = encode_replication_message(&ReplicationMessage::Ack(ReplicationAck::new(NonZeroU64::MIN))).unwrap();
    valid.push(0);
    assert_eq!(
        decode_replication_message(&valid),
        Err(ReplicationWireError::TrailingBytes)
    );
}

#[test]
fn decoder_checks_a_complete_spawn_identity_before_the_missing_suffix() {
    let message = ReplicationMessage::Snapshot(
        SnapshotBatch::new(
            NonZeroU64::MIN,
            Default::default(),
            vec![id(1)],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .unwrap(),
    );
    let mut bytes = encode_replication_message(&message).unwrap();
    let spawn_start = HEADER_BYTES + 3 * size_of::<u64>() + size_of::<u32>();
    bytes.truncate(spawn_start + size_of::<u64>());
    assert_eq!(decode_replication_message(&bytes), Err(ReplicationWireError::Truncated));

    bytes[spawn_start..].fill(0);
    assert_eq!(
        decode_replication_message(&bytes),
        Err(ReplicationWireError::InvalidHeader)
    );
}

#[test]
fn decoder_rejects_tampered_schema_and_oversized_lengths() {
    let schema = ScriptReplicationSchema::try_new(
        vec![ScriptSchemaRow::new(10, 20, 30)],
        acacia_script_fields::ReferenceSchemaDigest::new(1),
    )
    .unwrap();
    let schema_offer = ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema);
    let digest_offset = HEADER_BYTES + postcard::to_allocvec(&schema_offer.generation()).unwrap().len();
    let mut offer = encode_replication_message(&ReplicationMessage::SchemaOffer(schema_offer)).unwrap();
    offer[digest_offset] ^= 1;
    assert!(matches!(
        decode_replication_message(&offer),
        Err(ReplicationWireError::InvalidSchema(_))
    ));

    let schema_offer = ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema);
    let reference_digest_offset = HEADER_BYTES
        + postcard::to_allocvec(&schema_offer.generation()).unwrap().len()
        + postcard::to_allocvec(&schema_offer.digest()).unwrap().len();
    let mut reference_digest = encode_replication_message(&ReplicationMessage::SchemaOffer(schema_offer)).unwrap();
    reference_digest[reference_digest_offset] ^= 1;
    assert!(matches!(
        decode_replication_message(&reference_digest),
        Err(ReplicationWireError::InvalidSchema(_))
    ));

    let mut snapshot = Vec::from([b'A', b'C', b'I', b'R', REPLICATION_WIRE_VERSION, 3, 0, 0]);
    snapshot.extend_from_slice(&1_u64.to_le_bytes());
    snapshot.extend_from_slice(&[0; 16]);
    snapshot.extend_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        decode_replication_message(&snapshot),
        Err(ReplicationWireError::StructuralLimit)
    );

    let oversized = u32::try_from(MAX_APPLICATION_PAYLOAD_BYTES).unwrap() + 1;
    for length in [oversized, u32::MAX] {
        let mut script = Vec::new();
        NetWriter::new(&mut script).write_u32(length);
        assert_eq!(decode_scripts(1, &script), Err(ReplicationWireError::PayloadLimit));
    }
}

/// Decodes a snapshot that says it holds `count` scripts and ends in `scripts`.
fn decode_scripts(count: u32, scripts: &[u8]) -> Result<ReplicationMessage, ReplicationWireError> {
    let mut bytes = Vec::from([b'A', b'C', b'I', b'R', REPLICATION_WIRE_VERSION, 3, 0, 0]);
    bytes.extend_from_slice(&1_u64.to_le_bytes());
    bytes.extend_from_slice(&[0; 16]);
    for count in [0, 0, 0, count] {
        bytes.extend_from_slice(&count.to_le_bytes());
    }
    bytes.extend_from_slice(scripts);
    decode_replication_message(&bytes)
}

#[test]
fn decoder_refuses_script_lengths_the_message_does_not_hold() {
    for (count, scripts) in [
        (4, &[1, 5, 1, 5, 1, 5, 1][..]),
        (1, &[]),
        (1, &[0x80, 0x80]),
        (1, &[3, 5, 5]),
    ] {
        assert_eq!(decode_scripts(count, scripts), Err(ReplicationWireError::Truncated));
    }
    assert_eq!(
        decode_scripts(1, &[0xff; 11]),
        Err(ReplicationWireError::LengthOverflow)
    );
    assert_eq!(
        decode_scripts(1, &[0, 0]),
        Err(ReplicationWireError::EmptyScriptSnapshot)
    );
}

#[test]
fn a_script_sits_in_its_message_behind_a_varint_length() {
    let batch = |scripts| {
        let batch = SnapshotBatch::new(NonZeroU64::MIN, Default::default(), vec![], vec![], vec![], scripts);
        encode_replication_message(&ReplicationMessage::Snapshot(batch.unwrap())).unwrap()
    };
    let empty = batch(vec![]).len();
    assert_eq!(batch(vec![vec![5; 127]]).len(), empty + 1 + 127);
    assert_eq!(batch(vec![vec![5; 128], vec![6]]).len(), empty + 2 + 128 + 2);
}

#[test]
fn ownership_round_trips_full_width_ids_and_rejects_invalid_structure() {
    use crate::core::net::ConnectionId;
    let owner = NetworkEntityOwner::new(id(u64::MAX), Some(ConnectionId(u64::MAX))).unwrap();
    let batch = SnapshotBatch::new(
        NonZeroU64::MIN,
        Default::default(),
        vec![id(u64::MAX)],
        vec![],
        vec![],
        vec![],
    )
    .unwrap()
    .with_owners(vec![owner])
    .unwrap();
    let message = ReplicationMessage::Snapshot(batch.clone());
    let bytes = encode_replication_message(&message).unwrap();
    assert_eq!(decode_replication_message(&bytes).unwrap(), message);
    for length in bytes.len() - 16..bytes.len() {
        assert!(decode_replication_message(&bytes[..length]).is_err());
    }
    let mut unsupported_version = bytes;
    let unsupported = REPLICATION_WIRE_VERSION + 1;
    unsupported_version[4] = unsupported;
    let error = decode_replication_message(&unsupported_version).unwrap_err();
    assert_eq!(error, ReplicationWireError::UnsupportedVersion(unsupported));
    assert_eq!(
        error.to_string(),
        format!("replication payload: unsupported version {unsupported}; expected {REPLICATION_WIRE_VERSION}")
    );
    assert!(batch.with_owners(vec![owner, owner]).is_err());
    assert!(NetworkEntityOwner::new(id(1), Some(ConnectionId(0))).is_err());
    assert_eq!(
        SnapshotBatch::new(
            NonZeroU64::MIN,
            Default::default(),
            vec![],
            vec![id(u64::MAX)],
            vec![],
            vec![]
        )
        .unwrap()
        .with_owners(vec![owner]),
        Err(ReplicationWireError::OwnerForDespawn)
    );
}

#[test]
fn node_metadata_requires_a_spawn_and_valid_dimension() {
    let node = ReplicatedNode::new(id(u64::MAX), acacia_node::NodeDimension::D2);
    let batch = SnapshotBatch::new(
        NonZeroU64::MIN,
        Default::default(),
        vec![node.entity],
        vec![],
        vec![],
        vec![],
    )
    .unwrap()
    .with_nodes(vec![node])
    .unwrap();
    let message = ReplicationMessage::Snapshot(batch.clone());
    let mut bytes = encode_replication_message(&message).unwrap();
    assert_eq!(decode_replication_message(&bytes).unwrap(), message);
    for length in bytes.len() - node.encoded_len()..bytes.len() {
        assert!(decode_replication_message(&bytes[..length]).is_err());
    }
    let dimension_offset = bytes.len() - 4 - node.encoded_len() + 8;
    bytes[dimension_offset] = 255;
    assert_eq!(
        decode_replication_message(&bytes),
        Err(ReplicationWireError::InvalidNodeDimension)
    );
    assert!(batch.with_nodes(vec![node, node]).is_err());
    let empty = SnapshotBatch::new(NonZeroU64::MIN, Default::default(), vec![], vec![], vec![], vec![]).unwrap();
    assert_eq!(
        empty.with_nodes(vec![node]),
        Err(ReplicationWireError::NodeWithoutSpawn)
    );
}

#[test]
fn authored_hierarchy_and_initial_pose_round_trip_without_partial_instances() {
    use acacia_core::NodePose2D;
    use acacia_scripting_core::spawn::SpawnPlacement;

    let asset = acacia_core::AssetId::new();
    let mut root = ReplicatedNode::new(id(10), acacia_node::NodeDimension::D2);
    root.source = Some(ReplicatedNodeSource {
        asset,
        source_node: uuid::Uuid::new_v4(),
        instance_root: root.entity,
    });
    root.local_pose = Some(SpawnPlacement::D2(NodePose2D::new(
        Vector2::new(12.0, -8.0),
        0.25,
        Vector2::new(2.0, 3.0),
    )));
    let mut child = ReplicatedNode::new(id(u64::MAX), acacia_node::NodeDimension::D2);
    child.parent = Some(root.entity);
    child.source = Some(ReplicatedNodeSource {
        asset,
        source_node: uuid::Uuid::new_v4(),
        instance_root: root.entity,
    });
    let make = |nodes| {
        SnapshotBatch::new(
            NonZeroU64::MIN,
            Default::default(),
            vec![id(10), id(u64::MAX)],
            vec![],
            vec![],
            vec![],
        )
        .unwrap()
        .with_nodes(nodes)
    };
    let message = ReplicationMessage::Snapshot(make(vec![root, child]).unwrap());
    let bytes = encode_replication_message(&message).unwrap();
    assert_eq!(decode_replication_message(&bytes).unwrap(), message);
    for length in 0..bytes.len() {
        assert!(decode_replication_message(&bytes[..length]).is_err());
    }
    assert_eq!(make(vec![child]), Err(ReplicationWireError::InvalidNodeSource));
    let mut different_asset = child;
    different_asset.source.as_mut().unwrap().asset = acacia_core::AssetId::new();
    assert_eq!(
        make(vec![root, different_asset]),
        Err(ReplicationWireError::InvalidNodeSource)
    );
    let mut duplicate_source = child;
    duplicate_source.source.as_mut().unwrap().source_node = root.source.unwrap().source_node;
    assert_eq!(
        make(vec![root, duplicate_source]),
        Err(ReplicationWireError::InvalidNodeSource)
    );
    root.parent = Some(child.entity);
    assert_eq!(make(vec![root, child]), Err(ReplicationWireError::InvalidNodeParent));
}

#[test]
fn initial_pose_rejects_nonfinite_values_and_invalid_quaternions() {
    use acacia_core::NodePose3D;
    use acacia_scripting_core::spawn::SpawnPlacement;

    let mut node = ReplicatedNode::new(id(1), acacia_node::NodeDimension::D3);
    for rotation in [[0.0; 4], [f32::NAN, 0.0, 0.0, 1.0], [f32::MAX; 4]] {
        node.local_pose = Some(SpawnPlacement::D3(NodePose3D::new(
            Vector3::ZERO,
            Quaternion::from_array(rotation),
            Vector3::ONE,
        )));
        assert_eq!(
            SnapshotBatch::new(
                NonZeroU64::MIN,
                Default::default(),
                vec![node.entity],
                vec![],
                vec![],
                vec![]
            )
            .unwrap()
            .with_nodes(vec![node]),
            Err(ReplicationWireError::InvalidNodePose),
        );
    }
}

#[test]
fn snapshot_time_preserves_full_width_values_and_validates_local_clock() {
    let time = SnapshotTime {
        tick: u64::MAX,
        elapsed_nanos: u64::MAX,
    };
    let batch = SnapshotBatch::new(NonZeroU64::MIN, time, vec![], vec![], vec![], vec![]).unwrap();
    let message = ReplicationMessage::Snapshot(batch);
    let bytes = encode_replication_message(&message).unwrap();
    assert_eq!(decode_replication_message(&bytes).unwrap(), message);
    for elapsed in [f64::NAN, f64::INFINITY, -1.0, f64::MAX] {
        let mut local = acacia_app::engine::TimeState::new().into_time();
        acacia_app::engine::TimeState::of_mut(&mut local).set_fixed_elapsed_secs(elapsed);
        assert_eq!(SnapshotTime::from_time(&local), Err(ReplicationWireError::InvalidClock));
    }
}
