use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_script_fields::field_map::{
    DYNAMIC_TAG_I32, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind,
    DynamicReferenceRole, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry, FieldMapMetadata,
    FieldMapResource, ReferenceBinding, ReferenceContract, ReferenceContractId, ReferenceFieldRole,
    ReferenceImplementer, ReferenceTypeEntry, ReplicationPolicy,
    seal_field_map_metadata_layout_fingerprints,
};
use {
    acacia_script_fields::GCHandle,
    acacia_scripting_core::{CallbackMask, ScriptTypeId, ScriptTypeMap},
};

use super::*;
use crate::replication::script::discover_script_replication_catalog;

const SCRIPT_TYPE_ID: u64 = 0x1020_3040_5060_7080;
const REFERENCE_TYPE_ID: u64 = 0xa1;

fn field_blob(
    type_id: u64,
    blob_size: u32,
    blob_alignment: u32,
    fields: Vec<FieldEntry>,
    dynamic_fields: Vec<DynamicFieldEntry>,
    dynamic_defaults: Vec<DynamicFieldDefault>,
) -> FieldBlobEntry {
    FieldBlobEntry {
        network_schema_id: 0,
        type_id,
        layout_fingerprint: 0,
        blob_size,
        blob_alignment,
        fields,
        dynamic_fields,
        default_blob: vec![0; blob_size as usize],
        dynamic_defaults,
    }
}

fn fixture() -> (ScriptRecordSchema, Arc<ReferenceSchema>) {
    let script = field_blob(
        SCRIPT_TYPE_ID,
        16,
        8,
        vec![
            FieldEntry {
                former_names: Vec::new(),
                replication: ReplicationPolicy::replicated(true, false),
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Root".to_owned(),
            },
            FieldEntry {
                former_names: Vec::new(),
                replication: ReplicationPolicy::NONE,
                type_tag: DYNAMIC_TAG_I32,
                ecs_offset: 8,
                name: "LocalOnly".to_owned(),
            },
        ],
        vec![DynamicFieldEntry {
            former_names: Vec::new(),
            replication: ReplicationPolicy::replicated(false, false),
            kind: DynamicFieldKind::List,
            element_tag: FIELD_TAG_REFERENCE_RID,
            key_tag: 0,
            value_tag: 0,
            name: "Links".to_owned(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }],
        vec![DynamicFieldDefault {
            name: "Links".to_owned(),
            bytes: 0i32.to_le_bytes().to_vec(),
        }],
    );
    let reference = ReferenceTypeEntry {
        full_name: "Game.ReferenceA".to_owned(),
        factory_eligible: true,
        field_blob: field_blob(
            REFERENCE_TYPE_ID,
            8,
            8,
            vec![FieldEntry {
                former_names: Vec::new(),
                replication: ReplicationPolicy::NONE,
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Next".to_owned(),
            }],
            Vec::new(),
            Vec::new(),
        ),
    };
    let metadata = seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
        script_types: vec![script],
        reference_types: vec![reference],
        reference_contracts: vec![ReferenceContract {
            declared_type: "Game.ReferenceA".to_owned(),
            implementers: vec![ReferenceImplementer {
                full_name: "Game.ReferenceA".to_owned(),
                type_id: REFERENCE_TYPE_ID,
            }],
        }],
        reference_bindings: vec![
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: SCRIPT_TYPE_ID,
                field_name: "Root".to_owned(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: SCRIPT_TYPE_ID,
                field_name: "Links".to_owned(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: REFERENCE_TYPE_ID,
                field_name: "Next".to_owned(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            },
        ],
    })
    .unwrap();
    let script = metadata.script_types[0].clone();
    let field_map = FieldMapResource::from_metadata(metadata);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        ScriptTypeId(SCRIPT_TYPE_ID),
        "Game.NetworkScript".to_owned(),
        script.layout_fingerprint,
        CallbackMask::NONE,
    );
    script_types.register_field_blob(
        ScriptTypeId(SCRIPT_TYPE_ID),
        script.blob_size as usize,
        script.blob_alignment as usize,
        script.blob_size as usize,
    );
    let catalog = discover_script_replication_catalog(&field_map, &script_types).unwrap();
    (
        catalog.record(SCRIPT_TYPE_ID).unwrap().clone(),
        field_map.reference_schema(),
    )
}

fn source_cycle(schema: Arc<ReferenceSchema>) -> (ScriptReferenceTable, ReferenceId, ReferenceId) {
    let mut table = ScriptReferenceTable::new(schema);
    let mut transaction = table.transaction();
    let first = transaction.create(REFERENCE_TYPE_ID).unwrap();
    let second = transaction.create(REFERENCE_TYPE_ID).unwrap();
    transaction
        .replace_fixed(first, second.get().to_le_bytes().to_vec())
        .unwrap();
    transaction
        .replace_fixed(second, first.get().to_le_bytes().to_vec())
        .unwrap();
    transaction.commit().unwrap();
    table
        .try_install_gc_handle(first, GCHandle(0x1111))
        .unwrap();
    table
        .try_install_gc_handle(second, GCHandle(0x2222))
        .unwrap();
    (table, first, second)
}

fn source_fields(
    schema: &ScriptRecordSchema,
    first: ReferenceId,
    second: ReferenceId,
) -> Vec<ScriptFieldRecord> {
    schema
        .fields()
        .iter()
        .filter(|field| field.contains_reference_ordinals())
        .map(|field| {
            let bytes = match field.storage() {
                ScriptFieldStorage::Fixed => first.get().to_le_bytes().to_vec(),
                ScriptFieldStorage::Dynamic => {
                    let mut bytes = Vec::new();
                    bytes.extend_from_slice(&3i32.to_le_bytes());
                    bytes.extend_from_slice(&first.get().to_le_bytes());
                    bytes.extend_from_slice(&second.get().to_le_bytes());
                    bytes.extend_from_slice(&first.get().to_le_bytes());
                    bytes
                }
            };
            ScriptFieldRecord::try_new(
                field.field_id().get(),
                field.storage(),
                field.policy(),
                bytes,
            )
            .unwrap()
        })
        .collect()
}

fn fixed_target(table: &ScriptReferenceTable, id: ReferenceId) -> ReferenceId {
    let bytes: [u8; 8] = table.get(id).unwrap().fixed().try_into().unwrap();
    ReferenceId::new(u64::from_le_bytes(bytes)).unwrap()
}

fn stable_network_id(source_id: ReferenceId) -> Option<NetworkReferenceId> {
    NetworkReferenceId::new(source_id.get() + 100)
}

#[test]
fn script_reference_round_trip_preserves_fixed_dynamic_aliases_and_cycles() {
    let (script_schema, reference_schema) = fixture();
    let (source, first, second) = source_cycle(Arc::clone(&reference_schema));
    let source_fields = source_fields(&script_schema, first, second);
    let (detached_fields, attachment) = detach_script_reference_field_parts(
        &script_schema,
        &source_fields,
        &reference_schema,
        &source,
        &mut stable_network_id,
    )
    .unwrap();
    assert!(attachment.bytes().len() <= MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES);

    let mut destination = ScriptReferenceTable::new(Arc::clone(&reference_schema));
    for _ in 0..4 {
        destination.create(REFERENCE_TYPE_ID).unwrap();
    }
    let resolved = resolve_script_reference_fields(
        &script_schema,
        &detached_fields,
        &attachment,
        &reference_schema,
        &mut destination,
        &mut NetworkReferenceMap::default(),
    )
    .unwrap();
    let validated = validate_reference_fields(&script_schema, &resolved).unwrap();
    let roots = collect_reference_roots(&script_schema, &reference_schema, &validated).unwrap();
    let unique = roots
        .iter()
        .filter(|root| !root.is_null())
        .copied()
        .collect::<BTreeSet<_>>();
    assert_eq!(unique.len(), 2);
    assert!(unique.iter().all(|id| id.get() > 4));
    assert_eq!(destination.len(), 6);
    for id in &unique {
        assert!(unique.contains(&fixed_target(&destination, *id)));
        assert_eq!(destination.get(*id).unwrap().gc_handle(), GCHandle(0));
    }
    let duplicate_count = roots.iter().filter(|root| **root == roots[0]).count();
    assert!(duplicate_count >= 2);
}

#[test]
fn client_rejection_leaves_the_staged_table_unchanged() {
    let (script_schema, reference_schema) = fixture();
    let (source, first, second) = source_cycle(Arc::clone(&reference_schema));
    let source_fields = source_fields(&script_schema, first, second);
    let (detached_fields, attachment) = detach_script_reference_field_parts(
        &script_schema,
        &source_fields,
        &reference_schema,
        &source,
        &mut stable_network_id,
    )
    .unwrap();
    let mut malformed = attachment.bytes().to_vec();
    malformed[4..6].copy_from_slice(&u16::MAX.to_le_bytes());
    let malformed = ScriptReferenceAttachment::try_new(malformed).unwrap();

    let mut destination = ScriptReferenceTable::new(Arc::clone(&reference_schema));
    destination.create(REFERENCE_TYPE_ID).unwrap();
    let revision = destination.revision();
    let graph_revision = destination.graph_revision();
    assert!(matches!(
        resolve_script_reference_fields(
            &script_schema,
            &detached_fields,
            &malformed,
            &reference_schema,
            &mut destination,
            &mut NetworkReferenceMap::default(),
        ),
        Err(ScriptReferenceCompositionError::UnsupportedAttachmentVersion(u16::MAX))
    ));
    assert_eq!(destination.len(), 1);
    assert_eq!(destination.revision(), revision);
    assert_eq!(destination.graph_revision(), graph_revision);
}

#[test]
fn root_occurrence_validation_allows_set_reordering_but_rejects_hidden_roots() {
    let fields = [ReferenceId::new(2).unwrap(), ReferenceId::new(1).unwrap()];
    let schema = fixture().1;
    let mut table = ScriptReferenceTable::new(schema);
    let first = table.create(REFERENCE_TYPE_ID).unwrap();
    let second = table.create(REFERENCE_TYPE_ID).unwrap();
    let graph = table
        .detach_reference_graph(&[first, second], SCRIPT_REFERENCE_GRAPH_LIMITS)
        .unwrap();
    validate_root_occurrences(&fields, graph.roots()).unwrap();
    let hidden = [graph.roots()[0], graph.roots()[0]];
    assert!(matches!(
        validate_root_occurrences(&fields, &hidden),
        Err(ScriptReferenceCompositionError::RootOccurrenceMismatch { .. })
    ));
}

#[test]
fn network_identity_reuses_local_ids_across_attachments_and_later_updates() {
    let (script_schema, reference_schema) = fixture();
    let (mut source, first, second) = source_cycle(Arc::clone(&reference_schema));
    let source_fields = source_fields(&script_schema, first, second);
    let (detached_fields, attachment) = detach_script_reference_field_parts(
        &script_schema,
        &source_fields,
        &reference_schema,
        &source,
        &mut stable_network_id,
    )
    .unwrap();

    let mut destination = ScriptReferenceTable::new(Arc::clone(&reference_schema));
    let mut mappings = NetworkReferenceMap::default();
    let first_resolved = resolve_script_reference_fields(
        &script_schema,
        &detached_fields,
        &attachment,
        &reference_schema,
        &mut destination,
        &mut mappings,
    )
    .unwrap();
    let first_local = mappings.resolve(stable_network_id(first).unwrap()).unwrap();
    let second_local = mappings
        .resolve(stable_network_id(second).unwrap())
        .unwrap();
    let revision = destination.revision();
    let graph_revision = destination.graph_revision();

    let second_resolved = resolve_script_reference_fields(
        &script_schema,
        &detached_fields,
        &attachment,
        &reference_schema,
        &mut destination,
        &mut mappings,
    )
    .unwrap();
    assert_eq!(first_resolved, second_resolved);
    assert_eq!(
        mappings.resolve(stable_network_id(first).unwrap()),
        Some(first_local)
    );
    assert_eq!(
        mappings.resolve(stable_network_id(second).unwrap()),
        Some(second_local)
    );
    assert_eq!(destination.revision(), revision);
    assert_eq!(destination.graph_revision(), graph_revision);

    source
        .replace_fixed(first, ReferenceId::NULL.get().to_le_bytes().to_vec())
        .unwrap();
    let (updated_fields, updated_attachment) = detach_script_reference_field_parts(
        &script_schema,
        &source_fields,
        &reference_schema,
        &source,
        &mut stable_network_id,
    )
    .unwrap();
    resolve_script_reference_fields(
        &script_schema,
        &updated_fields,
        &updated_attachment,
        &reference_schema,
        &mut destination,
        &mut mappings,
    )
    .unwrap();
    assert_eq!(
        mappings.resolve(stable_network_id(first).unwrap()),
        Some(first_local)
    );
    assert_eq!(
        mappings.resolve(stable_network_id(second).unwrap()),
        Some(second_local)
    );
    assert_eq!(fixed_target(&destination, first_local), ReferenceId::NULL);
}

#[test]
fn conflicting_network_definitions_fail_without_committing_the_table() {
    let (script_schema, reference_schema) = fixture();
    let (mut source, first, second) = source_cycle(Arc::clone(&reference_schema));
    let source_fields = source_fields(&script_schema, first, second);
    let (first_fields, first_attachment) = detach_script_reference_field_parts(
        &script_schema,
        &source_fields,
        &reference_schema,
        &source,
        &mut stable_network_id,
    )
    .unwrap();
    source
        .replace_fixed(first, ReferenceId::NULL.get().to_le_bytes().to_vec())
        .unwrap();
    let (second_fields, second_attachment) = detach_script_reference_field_parts(
        &script_schema,
        &source_fields,
        &reference_schema,
        &source,
        &mut stable_network_id,
    )
    .unwrap();

    let mut destination = ScriptReferenceTable::new(Arc::clone(&reference_schema));
    destination.create(REFERENCE_TYPE_ID).unwrap();
    let revision = destination.revision();
    let graph_revision = destination.graph_revision();
    let mut context = NetworkReferenceApplyContext::new(NetworkReferenceMap::default());
    {
        let mut transaction = destination.transaction();
        resolve_script_reference_fields_in_transaction(
            &script_schema,
            &first_fields,
            &first_attachment,
            &reference_schema,
            &mut transaction,
            &mut context,
        )
        .unwrap();
        assert!(matches!(
            resolve_script_reference_fields_in_transaction(
                &script_schema,
                &second_fields,
                &second_attachment,
                &reference_schema,
                &mut transaction,
                &mut context,
            ),
            Err(ScriptReferenceCompositionError::ConflictingNetworkReferenceDefinition { .. })
        ));
    }
    assert_eq!(destination.len(), 1);
    assert_eq!(destination.revision(), revision);
    assert_eq!(destination.graph_revision(), graph_revision);
}

#[test]
fn network_attachment_rejects_missing_duplicate_zero_and_excess_identities() {
    let (script_schema, reference_schema) = fixture();
    let (source, first, second) = source_cycle(Arc::clone(&reference_schema));
    let source_fields = source_fields(&script_schema, first, second);
    assert!(matches!(
        detach_script_reference_field_parts(
            &script_schema,
            &source_fields,
            &reference_schema,
            &source,
            &mut |_| None,
        ),
        Err(ScriptReferenceCompositionError::MissingNetworkReferenceId { .. })
    ));
    let (_, attachment) = detach_script_reference_field_parts(
        &script_schema,
        &source_fields,
        &reference_schema,
        &source,
        &mut stable_network_id,
    )
    .unwrap();

    let mut duplicate = attachment.bytes().to_vec();
    let first_id = duplicate[16..24].to_vec();
    duplicate[24..32].copy_from_slice(&first_id);
    assert!(matches!(
        decode_network_reference_attachment(&duplicate, &reference_schema),
        Err(ScriptReferenceCompositionError::DuplicateNetworkReferenceId { .. })
    ));

    let mut zero = attachment.bytes().to_vec();
    zero[16..24].fill(0);
    assert!(matches!(
        decode_network_reference_attachment(&zero, &reference_schema),
        Err(ScriptReferenceCompositionError::ZeroNetworkReferenceId)
    ));

    assert!(NetworkReferenceId::new(MAX_NETWORK_REFERENCE_ID).is_some());
    assert!(NetworkReferenceId::new(MAX_NETWORK_REFERENCE_ID + 1).is_none());
    let mut out_of_range = attachment.bytes().to_vec();
    out_of_range[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(matches!(
        decode_network_reference_attachment(&out_of_range, &reference_schema),
        Err(
            ScriptReferenceCompositionError::NetworkReferenceIdOutOfRange {
                actual: u64::MAX,
                maximum: MAX_NETWORK_REFERENCE_ID,
            }
        )
    ));

    let mut excess = attachment.bytes().to_vec();
    excess[8..12].copy_from_slice(
        &u32::try_from(MAX_NETWORK_REFERENCES_PER_ENTITY + 1)
            .unwrap()
            .to_le_bytes(),
    );
    assert!(matches!(
        decode_network_reference_attachment(&excess, &reference_schema),
        Err(ScriptReferenceCompositionError::NetworkReferenceLimit { .. })
    ));
}
