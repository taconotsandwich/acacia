use super::*;
use crate::core::net_serializable::NetWriter;
use crate::replication::schema::{SchemaGeneration, ScriptReplicationSchema, ScriptSchemaRow};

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
        EcsIrMessage::SchemaOffer(ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema)),
        EcsIrMessage::SchemaAccept(ScriptSchemaAccept::new(SchemaGeneration::INITIAL, schema.digest())),
        EcsIrMessage::Snapshot(
            EcsIrSnapshotBatch::new(
                NonZeroU64::new(1).unwrap(),
                Default::default(),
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
            Default::default(),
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
            Default::default(),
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
            Default::default(),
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
    let mut ack = encode_ecs_ir_message(&EcsIrMessage::Ack(EcsIrAck::new(NonZeroU64::MIN))).unwrap();
    ack[HEADER_BYTES..HEADER_BYTES + 8].fill(0);
    assert_eq!(decode_ecs_ir_message(&ack), Err(EcsIrWireError::ZeroSequence));

    let mut valid = encode_ecs_ir_message(&EcsIrMessage::Ack(EcsIrAck::new(NonZeroU64::MIN))).unwrap();
    valid.push(0);
    assert_eq!(decode_ecs_ir_message(&valid), Err(EcsIrWireError::TrailingBytes));
}

#[test]
fn decoder_checks_a_complete_spawn_identity_before_the_missing_suffix() {
    let message = EcsIrMessage::Snapshot(
        EcsIrSnapshotBatch::new(
            NonZeroU64::MIN,
            Default::default(),
            vec![id(1)],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .unwrap(),
    );
    let mut bytes = encode_ecs_ir_message(&message).unwrap();
    let spawn_start = HEADER_BYTES + 3 * size_of::<u64>() + size_of::<u32>();
    bytes.truncate(spawn_start + size_of::<u64>());
    assert_eq!(decode_ecs_ir_message(&bytes), Err(EcsIrWireError::Truncated));

    bytes[spawn_start..].fill(0);
    assert_eq!(decode_ecs_ir_message(&bytes), Err(EcsIrWireError::InvalidHeader));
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
    let mut offer = encode_ecs_ir_message(&EcsIrMessage::SchemaOffer(schema_offer)).unwrap();
    offer[digest_offset] ^= 1;
    assert!(matches!(
        decode_ecs_ir_message(&offer),
        Err(EcsIrWireError::InvalidSchema(_))
    ));

    let schema_offer = ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema);
    let reference_digest_offset = HEADER_BYTES
        + postcard::to_allocvec(&schema_offer.generation()).unwrap().len()
        + postcard::to_allocvec(&schema_offer.digest()).unwrap().len();
    let mut reference_digest = encode_ecs_ir_message(&EcsIrMessage::SchemaOffer(schema_offer)).unwrap();
    reference_digest[reference_digest_offset] ^= 1;
    assert!(matches!(
        decode_ecs_ir_message(&reference_digest),
        Err(EcsIrWireError::InvalidSchema(_))
    ));

    let mut snapshot = Vec::from([b'A', b'C', b'I', b'R', ECS_IR_WIRE_VERSION, 3, 0, 0]);
    snapshot.extend_from_slice(&1_u64.to_le_bytes());
    snapshot.extend_from_slice(&[0; 16]);
    snapshot.extend_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(decode_ecs_ir_message(&snapshot), Err(EcsIrWireError::StructuralLimit));

    let oversized = u32::try_from(MAX_APPLICATION_PAYLOAD_BYTES).unwrap() + 1;
    for length in [oversized, u32::MAX] {
        let mut script = Vec::new();
        NetWriter::new(&mut script).write_u32(length);
        assert_eq!(decode_scripts(1, &script), Err(EcsIrWireError::PayloadLimit));
    }
}

/// Decodes a snapshot that says it holds `count` scripts and ends in `scripts`.
fn decode_scripts(count: u32, scripts: &[u8]) -> Result<EcsIrMessage, EcsIrWireError> {
    let mut bytes = Vec::from([b'A', b'C', b'I', b'R', ECS_IR_WIRE_VERSION, 3, 0, 0]);
    bytes.extend_from_slice(&1_u64.to_le_bytes());
    bytes.extend_from_slice(&[0; 16]);
    for count in [0, 0, 0, count] {
        bytes.extend_from_slice(&count.to_le_bytes());
    }
    bytes.extend_from_slice(scripts);
    decode_ecs_ir_message(&bytes)
}

#[test]
fn decoder_refuses_script_lengths_the_message_does_not_hold() {
    for (count, scripts) in [
        (4, &[1, 5, 1, 5, 1, 5, 1][..]),
        (1, &[]),
        (1, &[0x80, 0x80]),
        (1, &[3, 5, 5]),
    ] {
        assert_eq!(decode_scripts(count, scripts), Err(EcsIrWireError::Truncated));
    }
    assert_eq!(decode_scripts(1, &[0xff; 11]), Err(EcsIrWireError::LengthOverflow));
    assert_eq!(decode_scripts(1, &[0, 0]), Err(EcsIrWireError::EmptyScriptSnapshot));
}

#[test]
fn a_script_sits_in_its_message_behind_a_varint_length() {
    let batch = |scripts| {
        let batch = EcsIrSnapshotBatch::new(NonZeroU64::MIN, Default::default(), vec![], vec![], vec![], scripts);
        encode_ecs_ir_message(&EcsIrMessage::Snapshot(batch.unwrap())).unwrap()
    };
    let empty = batch(vec![]).len();
    assert_eq!(batch(vec![vec![5; 127]]).len(), empty + 1 + 127);
    assert_eq!(batch(vec![vec![5; 128], vec![6]]).len(), empty + 2 + 128 + 2);
}

#[test]
fn ownership_round_trips_full_width_ids_and_rejects_invalid_structure() {
    use crate::core::net::ConnectionId;
    let owner = EcsIrEntityOwner::new(id(u64::MAX), Some(ConnectionId(u64::MAX))).unwrap();
    let batch = EcsIrSnapshotBatch::new(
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
    let message = EcsIrMessage::Snapshot(batch.clone());
    let bytes = encode_ecs_ir_message(&message).unwrap();
    assert_eq!(decode_ecs_ir_message(&bytes).unwrap(), message);
    for length in bytes.len() - 16..bytes.len() {
        assert!(decode_ecs_ir_message(&bytes[..length]).is_err());
    }
    let mut unsupported_version = bytes;
    let unsupported = ECS_IR_WIRE_VERSION + 1;
    unsupported_version[4] = unsupported;
    let error = decode_ecs_ir_message(&unsupported_version).unwrap_err();
    assert_eq!(error, EcsIrWireError::UnsupportedVersion(unsupported));
    assert_eq!(
        error.to_string(),
        format!("ECS IR payload: unsupported version {unsupported}; expected {ECS_IR_WIRE_VERSION}")
    );
    assert!(batch.with_owners(vec![owner, owner]).is_err());
    assert!(EcsIrEntityOwner::new(id(1), Some(ConnectionId(0))).is_err());
    assert_eq!(
        EcsIrSnapshotBatch::new(
            NonZeroU64::MIN,
            Default::default(),
            vec![],
            vec![id(u64::MAX)],
            vec![],
            vec![]
        )
        .unwrap()
        .with_owners(vec![owner]),
        Err(EcsIrWireError::OwnerForDespawn)
    );
}

#[test]
fn node_metadata_requires_a_spawn_and_valid_dimension() {
    let node = EcsIrNode::new(id(u64::MAX), acacia_node::NodeDimension::D2);
    let batch = EcsIrSnapshotBatch::new(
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
    let message = EcsIrMessage::Snapshot(batch.clone());
    let mut bytes = encode_ecs_ir_message(&message).unwrap();
    assert_eq!(decode_ecs_ir_message(&bytes).unwrap(), message);
    for length in bytes.len() - node.encoded_len()..bytes.len() {
        assert!(decode_ecs_ir_message(&bytes[..length]).is_err());
    }
    let dimension_offset = bytes.len() - 4 - node.encoded_len() + 8;
    bytes[dimension_offset] = 255;
    assert_eq!(decode_ecs_ir_message(&bytes), Err(EcsIrWireError::InvalidNodeDimension));
    assert!(batch.with_nodes(vec![node, node]).is_err());
    let empty = EcsIrSnapshotBatch::new(NonZeroU64::MIN, Default::default(), vec![], vec![], vec![], vec![]).unwrap();
    assert_eq!(empty.with_nodes(vec![node]), Err(EcsIrWireError::NodeWithoutSpawn));
}

#[test]
fn authored_hierarchy_and_initial_pose_round_trip_without_partial_instances() {
    use acacia_core::NodePose2D;
    use acacia_scripting_core::spawn::SpawnPlacement;
    use glam::Vec2;
    let asset = acacia_core::AssetId::new();
    let mut root = EcsIrNode::new(id(10), acacia_node::NodeDimension::D2);
    root.source = Some(EcsIrNodeSource {
        asset,
        source_node: uuid::Uuid::new_v4(),
        instance_root: root.entity,
    });
    root.local_pose = Some(SpawnPlacement::D2(NodePose2D::new(
        Vec2::new(12.0, -8.0),
        0.25,
        Vec2::new(2.0, 3.0),
    )));
    let mut child = EcsIrNode::new(id(u64::MAX), acacia_node::NodeDimension::D2);
    child.parent = Some(root.entity);
    child.source = Some(EcsIrNodeSource {
        asset,
        source_node: uuid::Uuid::new_v4(),
        instance_root: root.entity,
    });
    let make = |nodes| {
        EcsIrSnapshotBatch::new(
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
    let message = EcsIrMessage::Snapshot(make(vec![root, child]).unwrap());
    let bytes = encode_ecs_ir_message(&message).unwrap();
    assert_eq!(decode_ecs_ir_message(&bytes).unwrap(), message);
    for length in 0..bytes.len() {
        assert!(decode_ecs_ir_message(&bytes[..length]).is_err());
    }
    assert_eq!(make(vec![child]), Err(EcsIrWireError::InvalidNodeSource));
    let mut different_asset = child;
    different_asset.source.as_mut().unwrap().asset = acacia_core::AssetId::new();
    assert_eq!(
        make(vec![root, different_asset]),
        Err(EcsIrWireError::InvalidNodeSource)
    );
    let mut duplicate_source = child;
    duplicate_source.source.as_mut().unwrap().source_node = root.source.unwrap().source_node;
    assert_eq!(
        make(vec![root, duplicate_source]),
        Err(EcsIrWireError::InvalidNodeSource)
    );
    root.parent = Some(child.entity);
    assert_eq!(make(vec![root, child]), Err(EcsIrWireError::InvalidNodeParent));
}

#[test]
fn initial_pose_rejects_nonfinite_values_and_invalid_quaternions() {
    use acacia_core::NodePose3D;
    use acacia_scripting_core::spawn::SpawnPlacement;
    use glam::{Quat, Vec3};
    let mut node = EcsIrNode::new(id(1), acacia_node::NodeDimension::D3);
    for rotation in [[0.0; 4], [f32::NAN, 0.0, 0.0, 1.0], [f32::MAX; 4]] {
        node.local_pose = Some(SpawnPlacement::D3(NodePose3D::new(
            Vec3::ZERO,
            Quat::from_array(rotation),
            Vec3::ONE,
        )));
        assert_eq!(
            EcsIrSnapshotBatch::new(
                NonZeroU64::MIN,
                Default::default(),
                vec![node.entity],
                vec![],
                vec![],
                vec![]
            )
            .unwrap()
            .with_nodes(vec![node]),
            Err(EcsIrWireError::InvalidNodePose),
        );
    }
}

#[test]
fn snapshot_time_preserves_full_width_values_and_validates_local_clock() {
    let time = EcsIrSnapshotTime {
        tick: u64::MAX,
        elapsed_nanos: u64::MAX,
    };
    let batch = EcsIrSnapshotBatch::new(NonZeroU64::MIN, time, vec![], vec![], vec![], vec![]).unwrap();
    let message = EcsIrMessage::Snapshot(batch);
    let bytes = encode_ecs_ir_message(&message).unwrap();
    assert_eq!(decode_ecs_ir_message(&bytes).unwrap(), message);
    for elapsed in [f64::NAN, f64::INFINITY, -1.0, f64::MAX] {
        let mut local = acacia_app::Time::new();
        acacia_app::engine::TimeState::of_mut(&mut local).set_fixed_elapsed_secs(elapsed);
        assert_eq!(EcsIrSnapshotTime::from_time(&local), Err(EcsIrWireError::InvalidClock));
    }
}
