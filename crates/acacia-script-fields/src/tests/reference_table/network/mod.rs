use std::sync::Arc;

use crate::field_map::{
    DYNAMIC_TAG_I32, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole,
    FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry, FieldMapMetadata, FieldMapResource, ReferenceBinding,
    ReferenceContract, ReferenceContractId, ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry,
    SerializedTypeOwnerKind, reflection::seal_field_map_metadata_layout_fingerprints,
};
use crate::reference_table::GCHandle;

use super::super::schema_types::ReferenceSchema;
use super::super::table_types::{ReferenceTableTransaction, ScriptReferenceTable};
use super::super::types::ReferenceId;
use super::errors::{DetachedReferenceGraphError, ReferenceFieldRemapError};
use super::field::{DETACHED_GRAPH_VERSION, ReferenceFieldStorage};
use super::graph::{DetachedReferenceGraph, DetachedReferenceGraphLimits, DetachedReferenceId};

const TYPE_A: u64 = 0xa1;
const TYPE_B: u64 = 0xb2;

fn limits() -> DetachedReferenceGraphLimits {
    DetachedReferenceGraphLimits::new(16, 16, 4 * 1024, 8 * 1024)
}

fn field_blob(
    type_id: u64,
    blob_size: u32,
    fields: Vec<FieldEntry>,
    dynamic_fields: Vec<DynamicFieldEntry>,
    dynamic_defaults: Vec<DynamicFieldDefault>,
) -> FieldBlobEntry {
    FieldBlobEntry {
        network_schema_id: 0,
        type_id,
        layout_fingerprint: 0,
        blob_size,
        blob_alignment: if blob_size == 0 { 1 } else { 8 },
        fields,
        dynamic_fields,
        default_blob: vec![0; blob_size as usize],
        dynamic_defaults,
    }
}

fn schema() -> Arc<ReferenceSchema> {
    let type_a = ReferenceTypeEntry {
        full_name: "Game.ReferenceA".to_owned(),
        factory_eligible: true,
        field_blob: field_blob(
            TYPE_A,
            8,
            vec![FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Next".to_owned(),
            }],
            vec![DynamicFieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                kind: DynamicFieldKind::Set,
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
        ),
    };
    let type_b = ReferenceTypeEntry {
        full_name: "Game.ReferenceB".to_owned(),
        factory_eligible: true,
        field_blob: field_blob(
            TYPE_B,
            4,
            vec![FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: DYNAMIC_TAG_I32,
                ecs_offset: 0,
                name: "Value".to_owned(),
            }],
            Vec::new(),
            Vec::new(),
        ),
    };
    let metadata = seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
        script_types: Vec::new(),
        reference_types: vec![type_a, type_b],
        reference_contracts: vec![ReferenceContract {
            declared_type: "Game.ReferenceA".to_owned(),
            implementers: vec![
                ReferenceImplementer {
                    full_name: "Game.ReferenceA".to_owned(),
                    type_id: TYPE_A,
                },
                ReferenceImplementer {
                    full_name: "Game.ReferenceB".to_owned(),
                    type_id: TYPE_B,
                },
            ],
        }],
        reference_bindings: vec![
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: TYPE_A,
                field_name: "Next".to_owned(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: TYPE_A,
                field_name: "Links".to_owned(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            },
        ],
    })
    .unwrap();
    FieldMapResource::from_metadata(metadata).reference_schema()
}

fn read_fixed_rid(table: &ReferenceTableTransaction<'_>, id: ReferenceId) -> ReferenceId {
    let bytes: [u8; 8] = table.get(id).unwrap().fixed().try_into().unwrap();
    ReferenceId::new(u64::from_le_bytes(bytes)).unwrap()
}

fn source_cycle() -> (ScriptReferenceTable, ReferenceId, ReferenceId) {
    let mut table = ScriptReferenceTable::new(schema());
    table.create(TYPE_A).unwrap();
    let mut transaction = table.transaction();
    let first = transaction.create(TYPE_A).unwrap();
    let second = transaction.create(TYPE_A).unwrap();
    transaction
        .replace_fixed(first, second.value().to_le_bytes().to_vec())
        .unwrap();
    transaction
        .replace_fixed(second, first.value().to_le_bytes().to_vec())
        .unwrap();
    transaction.commit().unwrap();
    table.try_install_gc_handle(first, GCHandle(0x1111)).unwrap();
    table.try_install_gc_handle(second, GCHandle(0x2222)).unwrap();
    (table, first, second)
}

#[test]
fn selected_field_helper_remaps_fixed_and_dynamic_rids_without_owner_payload() {
    let schema = schema();
    let fixed = 7u64.to_le_bytes();
    let remapped = schema
        .remap_reference_field_payload(
            SerializedTypeOwnerKind::Reference,
            TYPE_A,
            "Next",
            ReferenceFieldStorage::Fixed,
            &fixed,
            |id| {
                assert_eq!(id.value(), 7);
                ReferenceId::new(2)
            },
        )
        .unwrap();
    assert_eq!(remapped, 2u64.to_le_bytes());

    let mut set = Vec::new();
    set.extend_from_slice(&2i32.to_le_bytes());
    set.extend_from_slice(&1u64.to_le_bytes());
    set.extend_from_slice(&3u64.to_le_bytes());
    let remapped = schema
        .remap_reference_field_payload(
            SerializedTypeOwnerKind::Reference,
            TYPE_A,
            "Links",
            ReferenceFieldStorage::Dynamic,
            &set,
            |_| ReferenceId::new(2),
        )
        .unwrap();
    assert_eq!(&remapped[..4], &1i32.to_le_bytes());
    assert_eq!(&remapped[4..], &2u64.to_le_bytes());
}

#[test]
fn selected_field_helper_rejects_wrong_storage_size_and_non_rid_fields() {
    let schema = schema();
    assert!(matches!(
        schema.remap_reference_field_payload(
            SerializedTypeOwnerKind::Reference,
            TYPE_A,
            "Links",
            ReferenceFieldStorage::Fixed,
            &[],
            Ok,
        ),
        Err(ReferenceFieldRemapError::StorageMismatch {
            expected: ReferenceFieldStorage::Dynamic,
            actual: ReferenceFieldStorage::Fixed,
            ..
        })
    ));
    assert!(matches!(
        schema.remap_reference_field_payload(
            SerializedTypeOwnerKind::Reference,
            TYPE_A,
            "Next",
            ReferenceFieldStorage::Fixed,
            &[0; 7],
            Ok,
        ),
        Err(ReferenceFieldRemapError::PayloadSize {
            expected: 8,
            actual: 7,
            ..
        })
    ));
    assert!(matches!(
        schema.remap_reference_field_payload(
            SerializedTypeOwnerKind::Reference,
            TYPE_B,
            "Value",
            ReferenceFieldStorage::Fixed,
            &0i32.to_le_bytes(),
            Ok,
        ),
        Err(ReferenceFieldRemapError::NoReferenceSlots { .. })
    ));
}

#[test]
fn detached_graph_round_trip_preserves_alias_cycle_and_allocates_fresh_ids() {
    let (source, first, second) = source_cycle();
    let roots = [first, second, first, ReferenceId::NULL];
    let raw_graph = source.detach_reference_graph(&roots, limits()).unwrap();
    let (graph, source_ids) = source.detach_reference_graph_with_sources(&roots, limits()).unwrap();
    assert_eq!(graph, raw_graph);
    assert_eq!(source_ids, vec![first, second]);
    assert_eq!(
        graph.roots().iter().map(|root| root.value()).collect::<Vec<_>>(),
        vec![1, 2, 1, 0]
    );
    assert_eq!(graph.nodes().len(), 2);
    for node in graph.nodes() {
        assert_eq!(node.concrete_type_id(), TYPE_A);
    }
    let encoded = graph.encode(source.schema(), limits()).unwrap();
    assert_eq!(encoded, graph.encode(source.schema(), limits()).unwrap());
    let decoded = DetachedReferenceGraph::decode(&encoded, source.schema(), limits()).unwrap();
    assert_eq!(decoded, graph);

    let mut destination = ScriptReferenceTable::new(schema());
    for _ in 0..5 {
        destination.create(TYPE_A).unwrap();
    }
    let mut transaction = destination.transaction();
    let prepared = transaction
        .prepare_detached_reference_graph(&decoded, limits())
        .unwrap();
    assert_eq!(prepared.roots()[0], prepared.roots()[2]);
    assert_eq!(prepared.roots()[3], ReferenceId::NULL);
    assert_ne!(prepared.roots()[0], first);
    assert_ne!(prepared.roots()[1], second);
    assert_eq!(read_fixed_rid(&transaction, prepared.roots()[0]), prepared.roots()[1]);
    assert_eq!(read_fixed_rid(&transaction, prepared.roots()[1]), prepared.roots()[0]);
    for adopted in prepared.adopted() {
        assert_eq!(transaction.get(adopted.id()).unwrap().gc_handle(), GCHandle(0));
    }
    transaction.commit().unwrap();
    assert_eq!(destination.len(), 7);
}

#[test]
fn graph_exports_only_nodes_reachable_from_selected_roots() {
    let (source, first, _) = source_cycle();
    let graph = source.detach_reference_graph(&[first], limits()).unwrap();
    assert_eq!(graph.nodes().len(), 2);
    assert_eq!(graph.roots(), &[DetachedReferenceId(1)]);
    assert_eq!(source.len(), 3);
}

#[test]
fn strict_codec_rejects_version_flags_ranges_and_trailing_bytes() {
    let (source, first, _) = source_cycle();
    let graph = source.detach_reference_graph(&[first], limits()).unwrap();
    let encoded = graph.encode(source.schema(), limits()).unwrap();

    let mut wrong_version = encoded.clone();
    let unsupported = DETACHED_GRAPH_VERSION + 1;
    wrong_version[4..6].copy_from_slice(&unsupported.to_le_bytes());
    assert_eq!(
        DetachedReferenceGraph::decode(&wrong_version, source.schema(), limits()),
        Err(DetachedReferenceGraphError::UnsupportedVersion(unsupported))
    );

    let mut flags = encoded.clone();
    flags[6..8].copy_from_slice(&1u16.to_le_bytes());
    assert_eq!(
        DetachedReferenceGraph::decode(&flags, source.schema(), limits()),
        Err(DetachedReferenceGraphError::UnsupportedFlags(1))
    );

    let mut invalid_root = encoded.clone();
    invalid_root[16..20].copy_from_slice(&3u32.to_le_bytes());
    assert!(matches!(
        DetachedReferenceGraph::decode(&invalid_root, source.schema(), limits()),
        Err(DetachedReferenceGraphError::RootOutOfRange {
            root_index: 0,
            local_id: 3,
            node_count: 2
        })
    ));

    let mut trailing = encoded;
    trailing.push(0);
    assert_eq!(
        DetachedReferenceGraph::decode(&trailing, source.schema(), limits()),
        Err(DetachedReferenceGraphError::TrailingBytes(1))
    );
}

#[test]
fn invalid_graph_rejection_does_not_mutate_the_staged_table() {
    let (source, first, _) = source_cycle();
    let mut graph = source.detach_reference_graph(&[first], limits()).unwrap();
    graph.nodes[0].layout_id ^= 1;

    let mut destination = ScriptReferenceTable::new(schema());
    let existing = destination.create(TYPE_A).unwrap();
    let mut transaction = destination.transaction();
    assert!(matches!(
        transaction.prepare_detached_reference_graph(&graph, limits()),
        Err(DetachedReferenceGraphError::LayoutMismatch { local_id: 1, .. })
    ));
    assert!(transaction.get(existing).is_some());
    let next = transaction.create(TYPE_A).unwrap();
    assert_eq!(next.value(), existing.value() + 1);
    transaction.commit().unwrap();
    assert_eq!(destination.len(), 2);
}

#[test]
fn graph_limits_are_enforced_before_export_or_decode_allocation() {
    let (source, first, _) = source_cycle();
    let one_node = DetachedReferenceGraphLimits::new(16, 1, 4 * 1024, 8 * 1024);
    assert!(matches!(
        source.detach_reference_graph(&[first], one_node),
        Err(DetachedReferenceGraphError::LimitExceeded {
            resource: "detached reference nodes",
            limit: 1,
            actual: 2
        })
    ));

    let graph = source.detach_reference_graph(&[first], limits()).unwrap();
    let encoded = graph.encode(source.schema(), limits()).unwrap();
    let tiny_wire = DetachedReferenceGraphLimits::new(16, 16, 4 * 1024, encoded.len() - 1);
    assert!(matches!(
        DetachedReferenceGraph::decode(&encoded, source.schema(), tiny_wire),
        Err(DetachedReferenceGraphError::LimitExceeded {
            resource: "detached graph wire bytes",
            ..
        })
    ));
}

#[test]
fn null_only_graph_round_trips_without_allocating_references() {
    let source = ScriptReferenceTable::new(schema());
    let graph = source.detach_reference_graph(&[ReferenceId::NULL], limits()).unwrap();
    assert!(graph.nodes().is_empty());
    let encoded = graph.encode(source.schema(), limits()).unwrap();
    let decoded = DetachedReferenceGraph::decode(&encoded, source.schema(), limits()).unwrap();

    let mut destination = ScriptReferenceTable::new(schema());
    let mut transaction = destination.transaction();
    let prepared = transaction
        .prepare_detached_reference_graph(&decoded, limits())
        .unwrap();
    assert_eq!(prepared.roots(), &[ReferenceId::NULL]);
    assert!(prepared.adopted().is_empty());
    transaction.commit().unwrap();
    assert!(destination.is_empty());
}

#[test]
fn unreachable_second_node_reports_exact_local_id_and_multi_dynamic_wire_order() {
    use std::collections::BTreeMap;

    let (source, first, _) = source_cycle();
    let mut unreachable_graph = source.detach_reference_graph(&[first], limits()).unwrap();
    unreachable_graph.nodes[0].payload = crate::ReferencePayload::new(
        0u64.to_le_bytes().to_vec(),
        BTreeMap::from([("Links".to_owned(), 0i32.to_le_bytes().to_vec())]),
    );
    let mut table = ScriptReferenceTable::new(schema());
    let mut tx = table.transaction();
    assert_eq!(
        tx.prepare_detached_reference_graph(&unreachable_graph, limits()),
        Err(DetachedReferenceGraphError::UnreachableNode { local_id: 2 })
    );
    drop(tx);

    let type_multi = ReferenceTypeEntry {
        full_name: "Game.MultiDynamic".to_owned(),
        factory_eligible: true,
        field_blob: field_blob(
            TYPE_A,
            0,
            Vec::new(),
            vec![
                DynamicFieldEntry {
                    former_names: Vec::new(),
                    replication: Default::default(),
                    kind: DynamicFieldKind::List,
                    element_tag: FIELD_TAG_REFERENCE_RID,
                    key_tag: 0,
                    value_tag: 0,
                    name: "Links".to_owned(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
                DynamicFieldEntry {
                    former_names: Vec::new(),
                    replication: Default::default(),
                    kind: DynamicFieldKind::List,
                    element_tag: FIELD_TAG_REFERENCE_RID,
                    key_tag: 0,
                    value_tag: 0,
                    name: "MoreLinks".to_owned(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
            ],
            vec![
                DynamicFieldDefault {
                    name: "Links".to_owned(),
                    bytes: 0i32.to_le_bytes().to_vec(),
                },
                DynamicFieldDefault {
                    name: "MoreLinks".to_owned(),
                    bytes: 0i32.to_le_bytes().to_vec(),
                },
            ],
        ),
    };
    let metadata = seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
        script_types: Vec::new(),
        reference_types: vec![type_multi],
        reference_contracts: vec![ReferenceContract {
            declared_type: "Game.IMulti".to_owned(),
            implementers: vec![ReferenceImplementer {
                full_name: "Game.MultiDynamic".to_owned(),
                type_id: TYPE_A,
            }],
        }],
        reference_bindings: vec![
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: TYPE_A,
                field_name: "Links".to_owned(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: TYPE_A,
                field_name: "MoreLinks".to_owned(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            },
        ],
    })
    .unwrap();
    let multi_schema = FieldMapResource::from_metadata(metadata).reference_schema();
    let mut multi_table = ScriptReferenceTable::new(multi_schema.clone());
    let id = multi_table
        .insert(
            TYPE_A,
            crate::ReferencePayload::new(
                Vec::new(),
                BTreeMap::from([
                    ("Links".to_owned(), 0i32.to_le_bytes().to_vec()),
                    ("MoreLinks".to_owned(), 0i32.to_le_bytes().to_vec()),
                ]),
            ),
        )
        .unwrap();
    let graph = multi_table.detach_reference_graph(&[id], limits()).unwrap();
    let encoded = graph.encode(&multi_schema, limits()).unwrap();
    let decoded = DetachedReferenceGraph::decode(&encoded, &multi_schema, limits()).unwrap();
    assert_eq!(decoded, graph);

    let links_start = encoded
        .windows(b"Links".len())
        .position(|window| window == b"Links")
        .unwrap()
        - 4;
    let more_start = encoded
        .windows(b"MoreLinks".len())
        .position(|window| window == b"MoreLinks")
        .unwrap()
        - 4;
    let mut unsorted = Vec::with_capacity(encoded.len());
    unsorted.extend_from_slice(&encoded[..links_start]);
    unsorted.extend_from_slice(&encoded[more_start..]);
    unsorted.extend_from_slice(&encoded[links_start..more_start]);
    assert_eq!(
        DetachedReferenceGraph::decode(&unsorted, &multi_schema, limits()),
        Err(DetachedReferenceGraphError::NonCanonicalFieldOrder {
            previous: "MoreLinks".to_owned(),
            next: "Links".to_owned(),
        })
    );
}
