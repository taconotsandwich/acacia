use super::*;

#[test]
fn extraction_codec_and_prepared_commit_round_trip() {
    let (catalog, snapshot) = extracted_snapshot();
    assert_eq!(
        snapshot
            .fields()
            .iter()
            .map(|field| field.field_id().get())
            .collect::<Vec<_>>(),
        vec![1, 3]
    );
    assert!(snapshot.reference_attachment().is_none());

    let encoded = encode_script_snapshot(&snapshot).unwrap();
    let decoded = decode_script_snapshot(&encoded).unwrap();
    assert_eq!(decoded, snapshot);

    let prepared = prepare_script_snapshot(&catalog, decoded).unwrap();
    let mut fixed = vec![0; 8];
    fixed[4..8].copy_from_slice(&55i32.to_le_bytes());
    let mut dynamic = DynamicScriptFields::default();
    prepared.commit(Some(&mut fixed), Some(&mut dynamic)).unwrap();
    assert_eq!(&fixed[0..4], &120i32.to_le_bytes());
    assert_eq!(&fixed[4..8], &55i32.to_le_bytes());
    assert_eq!(
        dynamic.get(SCRIPT_TYPE_ID, "Name").unwrap().bytes,
        string_payload("Acacia")
    );
}

#[test]
fn commit_preflights_every_target_before_mutating_any_storage() {
    let (catalog, snapshot) = extracted_snapshot();
    let prepared = prepare_script_snapshot(&catalog, snapshot).unwrap();
    let mut short_blob = vec![9; 4];
    let mut dynamic = DynamicScriptFields::default();
    dynamic.set(
        SCRIPT_TYPE_ID,
        "Name".to_owned(),
        DynamicFieldValue::binary(string_payload("old")),
    );

    assert_eq!(
        prepared.commit(Some(&mut short_blob), Some(&mut dynamic)),
        Err(ScriptReplicationError::FixedBlobSizeMismatch { expected: 8, actual: 4 })
    );
    assert_eq!(short_blob, vec![9; 4]);
    assert_eq!(
        dynamic.get(SCRIPT_TYPE_ID, "Name").unwrap().bytes,
        string_payload("old")
    );
}

#[test]
fn snapshot_constructor_rejects_duplicate_and_unsorted_fields() {
    let field = ScriptFieldRecord::try_new(
        1,
        ScriptFieldStorage::Fixed,
        acacia_script_fields::ReplicationPolicy::replicated(false, false),
        1i32.to_le_bytes().to_vec(),
    )
    .unwrap();
    let identity = NetworkEntityId::new(1).unwrap();
    assert!(matches!(
        ScriptSnapshot::try_new(identity, 1, 1, 1, vec![field.clone(), field.clone()], None,),
        Err(ScriptReplicationError::DuplicateField { .. })
    ));
    let later = ScriptFieldRecord::try_new(
        2,
        ScriptFieldStorage::Fixed,
        acacia_script_fields::ReplicationPolicy::replicated(false, false),
        1i32.to_le_bytes().to_vec(),
    )
    .unwrap();
    assert!(matches!(
        ScriptSnapshot::try_new(identity, 1, 1, 1, vec![later, field], None),
        Err(ScriptReplicationError::NonCanonicalFieldOrder { .. })
    ));
}

#[test]
fn decoder_rejects_noncanonical_or_malformed_envelopes() {
    let (_, snapshot) = extracted_snapshot();
    let encoded = encode_script_snapshot(&snapshot).unwrap();

    let mut invalid_policy = encoded.clone();
    invalid_policy[53] = 2;
    assert_eq!(
        decode_script_snapshot(&invalid_policy),
        Err(ScriptReplicationError::InvalidReplicationPolicy { bits: 2 })
    );

    let mut unsupported_version = encoded.clone();
    let version = super::super::snapshot::SCRIPT_SNAPSHOT_VERSION;
    let unsupported = version + 1;
    unsupported_version[4..6].copy_from_slice(&unsupported.to_le_bytes());
    let error = decode_script_snapshot(&unsupported_version).unwrap_err();
    assert_eq!(
        error,
        ScriptReplicationError::UnsupportedSnapshotVersion { version: unsupported }
    );
    assert_eq!(
        error.to_string(),
        format!("script snapshot: unsupported version {unsupported}; expected {version}")
    );

    let mut trailing = encoded.clone();
    trailing.push(0);
    assert_eq!(
        decode_script_snapshot(&trailing),
        Err(ScriptReplicationError::TrailingSnapshotBytes { count: 1 })
    );
    assert!(matches!(
        decode_script_snapshot(&encoded[..encoded.len() - 1]),
        Err(ScriptReplicationError::TruncatedSnapshot { .. })
    ));

    let mut too_many_fields = encoded;
    too_many_fields[40..44].copy_from_slice(&((MAX_SCRIPT_FIELDS_PER_SNAPSHOT + 1) as u32).to_le_bytes());
    assert_eq!(
        decode_script_snapshot(&too_many_fields),
        Err(ScriptReplicationError::FieldCountLimit {
            actual: MAX_SCRIPT_FIELDS_PER_SNAPSHOT + 1
        })
    );
}

#[test]
fn preparation_enforces_schema_identity_storage_policy_size_and_payload() {
    let (catalog, snapshot) = extracted_snapshot();
    let identity = snapshot.entity();
    let fields = snapshot.fields().to_vec();
    let wrong_identity = ScriptSnapshot::try_new(
        identity,
        SCRIPT_TYPE_ID,
        snapshot.layout_id() + 1,
        snapshot.network_schema_id(),
        fields.clone(),
        None,
    )
    .unwrap();
    assert!(matches!(
        prepare_script_snapshot(&catalog, wrong_identity),
        Err(ScriptReplicationError::SchemaIdentityMismatch { .. })
    ));

    let wrong_storage = ScriptSnapshot::try_new(
        identity,
        SCRIPT_TYPE_ID,
        snapshot.layout_id(),
        snapshot.network_schema_id(),
        vec![
            ScriptFieldRecord::try_new(
                1,
                ScriptFieldStorage::Dynamic,
                acacia_script_fields::ReplicationPolicy::replicated(true, false),
                120i32.to_le_bytes().to_vec(),
            )
            .unwrap(),
            fields[1].clone(),
        ],
        None,
    )
    .unwrap();
    assert!(matches!(
        prepare_script_snapshot(&catalog, wrong_storage),
        Err(ScriptReplicationError::FieldStorageMismatch { .. })
    ));

    let wrong_policy = ScriptSnapshot::try_new(
        identity,
        SCRIPT_TYPE_ID,
        snapshot.layout_id(),
        snapshot.network_schema_id(),
        vec![
            ScriptFieldRecord::try_new(
                1,
                ScriptFieldStorage::Fixed,
                acacia_script_fields::ReplicationPolicy::replicated(false, false),
                120i32.to_le_bytes().to_vec(),
            )
            .unwrap(),
            fields[1].clone(),
        ],
        None,
    )
    .unwrap();
    assert!(matches!(
        prepare_script_snapshot(&catalog, wrong_policy),
        Err(ScriptReplicationError::FieldPolicyMismatch { .. })
    ));

    let wrong_size = ScriptSnapshot::try_new(
        identity,
        SCRIPT_TYPE_ID,
        snapshot.layout_id(),
        snapshot.network_schema_id(),
        vec![
            ScriptFieldRecord::try_new(
                1,
                ScriptFieldStorage::Fixed,
                acacia_script_fields::ReplicationPolicy::replicated(true, false),
                vec![1],
            )
            .unwrap(),
            fields[1].clone(),
        ],
        None,
    )
    .unwrap();
    assert!(matches!(
        prepare_script_snapshot(&catalog, wrong_size),
        Err(ScriptReplicationError::FixedFieldSizeMismatch { .. })
    ));

    let malformed_dynamic = ScriptSnapshot::try_new(
        identity,
        SCRIPT_TYPE_ID,
        snapshot.layout_id(),
        snapshot.network_schema_id(),
        vec![
            fields[0].clone(),
            ScriptFieldRecord::try_new(
                3,
                ScriptFieldStorage::Dynamic,
                acacia_script_fields::ReplicationPolicy::replicated(false, false),
                vec![2, 0, 0, 0, b'x'],
            )
            .unwrap(),
        ],
        None,
    )
    .unwrap();
    assert!(matches!(
        prepare_script_snapshot(&catalog, malformed_dynamic),
        Err(ScriptReplicationError::MalformedDynamicField { .. })
    ));
}
