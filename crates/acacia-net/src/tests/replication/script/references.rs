use super::super::wire_contract::{WireContracts, WireRecord};
use super::*;

pub(super) fn reference_catalog() -> ScriptReplicationCatalog {
    let layout_id = NonZeroU64::new(22).unwrap();
    let network_schema_id = NonZeroU64::new(33).unwrap();
    let field_id = NonZeroU32::new(1).unwrap();
    ScriptReplicationCatalog {
        wire: WireContracts {
            records: BTreeMap::from([(
                SCRIPT_TYPE_ID,
                WireRecord {
                    position: 0,
                    type_id: SCRIPT_TYPE_ID,
                    layout_id: layout_id.get(),
                    schema_id: network_schema_id.get(),
                    fields: vec![field_id],
                },
            )]),
            local_types: BTreeMap::from([(SCRIPT_TYPE_ID, SCRIPT_TYPE_ID)]),
            rows: vec![SCRIPT_TYPE_ID],
        },
        registration_revision: 8,
        schema: ScriptReplicationSchema::try_new(
            vec![ScriptSchemaRow::new(
                SCRIPT_TYPE_ID,
                layout_id.get(),
                network_schema_id.get(),
            )],
            acacia_script_fields::ReferenceSchemaDigest::new(1),
        )
        .unwrap(),
        records: BTreeMap::from([(
            SCRIPT_TYPE_ID,
            ScriptRecordSchema {
                script_type_id: NonZeroU64::new(SCRIPT_TYPE_ID).unwrap(),
                layout_id,
                network_schema_id,
                fixed_blob_size: 8,
                fields: vec![ScriptFieldSchema {
                    field_id,
                    canonical_name: "Target".to_owned(),
                    storage: ScriptFieldStorage::Fixed,
                    policy: acacia_script_fields::ReplicationPolicy::replicated(false, false),
                    contains_reference_ordinals: true,
                    fixed_offset: Some(0),
                    fixed_size: Some(8),
                    dynamic_entry: None,
                }],
            },
        )]),
        replicated_requirements: BTreeMap::from([(SCRIPT_TYPE_ID, Vec::new())]),
    }
}

/// A script of [`reference_catalog`] with its reference and attachment.
pub(super) fn reference_snapshot() -> ScriptSnapshot {
    let ordinal_field = ScriptFieldRecord::try_new(
        1,
        ScriptFieldStorage::Fixed,
        acacia_script_fields::ReplicationPolicy::replicated(false, false),
        1u64.to_le_bytes().to_vec(),
    )
    .unwrap();
    let attachment = ScriptReferenceAttachment::try_new(vec![1, 2, 3]).unwrap();
    ScriptSnapshot::try_new(
        NetworkEntityId::new(9).unwrap(),
        SCRIPT_TYPE_ID,
        22,
        33,
        vec![ordinal_field],
        Some(attachment),
    )
    .unwrap()
}

#[test]
fn detached_references_require_attachment_and_resolve_into_one_atomic_storage_plan() {
    let catalog = reference_catalog();
    let snapshot = reference_snapshot();
    let encoded = encode_script_snapshot(&catalog, &snapshot).unwrap();
    let prepared = prepare_script_snapshot(&catalog, decode_script_snapshot(&catalog, &encoded).unwrap()).unwrap();
    assert!(prepared.references().is_some());
    let mut untouched = vec![7; 8];
    assert_eq!(
        prepared.commit(Some(&mut untouched), None),
        Err(ScriptReplicationError::ReferenceIntegrationRequired)
    );
    assert_eq!(untouched, vec![7; 8]);

    let prepared = prepare_script_snapshot(&catalog, snapshot).unwrap();
    let resolved = ScriptFieldRecord::try_new(
        1,
        ScriptFieldStorage::Fixed,
        acacia_script_fields::ReplicationPolicy::replicated(false, false),
        44u64.to_le_bytes().to_vec(),
    )
    .unwrap();
    let storage = prepared.resolve_references(&catalog, vec![resolved]).unwrap();
    let mut fixed = vec![0; 8];
    storage.commit(Some(&mut fixed), None).unwrap();
    assert_eq!(fixed, 44u64.to_le_bytes());
}

#[test]
fn reference_resolution_rejects_any_field_identity_or_policy_change() {
    let catalog = reference_catalog();
    let snapshot = ScriptSnapshot::try_new(
        NetworkEntityId::new(9).unwrap(),
        SCRIPT_TYPE_ID,
        22,
        33,
        vec![
            ScriptFieldRecord::try_new(
                1,
                ScriptFieldStorage::Fixed,
                acacia_script_fields::ReplicationPolicy::replicated(false, false),
                1u64.to_le_bytes().to_vec(),
            )
            .unwrap(),
        ],
        Some(ScriptReferenceAttachment::try_new(vec![4]).unwrap()),
    )
    .unwrap();
    let prepared = prepare_script_snapshot(&catalog, snapshot).unwrap();
    let wrong = ScriptFieldRecord::try_new(
        1,
        ScriptFieldStorage::Fixed,
        acacia_script_fields::ReplicationPolicy::replicated(true, false),
        2u64.to_le_bytes().to_vec(),
    )
    .unwrap();
    assert!(matches!(
        prepared.resolve_references(&catalog, vec![wrong]),
        Err(ScriptReplicationError::ResolvedReferenceFieldMismatch { .. })
    ));
}
