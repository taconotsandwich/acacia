use std::cmp::Ordering as CmpOrdering;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::world::World;

use crate::field_map::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING, DynamicFieldDefault, DynamicFieldEntry,
    DynamicFieldKind, DynamicReferenceRole, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry, FieldMapMetadata,
    FieldMapResource, ReferenceBinding, ReferenceContract, ReferenceContractId, ReferenceFieldRole,
    ReferenceImplementer, ReferenceTypeEntry, SerializedTypeOwnerKind,
};

use super::GCHandle;
use super::fingerprints::{record_layout_signature, script_packet_layout_signature};
use super::mutation::{DetachedReferenceNode, ReferenceMutationPatch, ReferenceMutationSource};
use super::schema_types::ReferenceSchema;
use super::table_tail::ReferenceTableError;
use super::table_types::ScriptReferenceTable;
use super::types::{
    DETACHED_REFERENCE_EXTERNAL_FLAG, MAX_REFERENCE_ID, ReferenceEdgeSlot, ReferenceEdgeStorage, ReferenceId,
    ReferenceLayoutId, ReferencePayload, ReferenceRoleReplacement,
};
use super::utilities::{utf16_ordinal_cmp, validate_mutation_patch_order};

const SCRIPT: u64 = 0x51;
const TYPE_A: u64 = 0xa1;
const TYPE_B: u64 = 0xb2;

#[derive(Default)]
struct Targets {
    fixed: u64,
    scalar: u64,
    array: Vec<u64>,
    list: Vec<u64>,
    set: Vec<u64>,
    lookup: Vec<(String, u64)>,
    aggregates: Vec<u64>,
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

fn direct_dynamic(name: &str, kind: DynamicFieldKind) -> DynamicFieldEntry {
    let (element_tag, value_tag) = match kind {
        DynamicFieldKind::Scalar => (0, FIELD_TAG_REFERENCE_RID),
        _ => (FIELD_TAG_REFERENCE_RID, 0),
    };
    DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind,
        element_tag,
        key_tag: 0,
        value_tag,
        name: name.to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    }
}

fn fixture_metadata() -> FieldMapMetadata {
    let aggregate_layout = vec![AggregateLeaf {
        path: "Child".to_owned(),
        tag: FIELD_TAG_REFERENCE_RID,
        former_names: Vec::new(),
    }];
    let dynamic_fields = vec![
        direct_dynamic("Scalar", DynamicFieldKind::Scalar),
        direct_dynamic("Array", DynamicFieldKind::Array),
        direct_dynamic("List", DynamicFieldKind::List),
        direct_dynamic("Set", DynamicFieldKind::Set),
        DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: DYNAMIC_TAG_STRING,
            value_tag: DYNAMIC_TAG_AGGREGATE,
            name: "Lookup".to_owned(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: aggregate_layout.clone(),
        },
        DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::Array,
            element_tag: DYNAMIC_TAG_AGGREGATE,
            key_tag: 0,
            value_tag: 0,
            name: "Aggregates".to_owned(),
            element_layout: aggregate_layout,
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        },
    ];
    let dynamic_defaults = dynamic_fields
        .iter()
        .map(|field| DynamicFieldDefault {
            name: field.name.clone(),
            bytes: if field.kind == DynamicFieldKind::Scalar {
                0u64.to_le_bytes().to_vec()
            } else {
                0i32.to_le_bytes().to_vec()
            },
        })
        .collect();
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
            dynamic_fields,
            dynamic_defaults,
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
    let script = field_blob(
        SCRIPT,
        8,
        vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_REFERENCE_RID,
            ecs_offset: 0,
            name: "Root".to_owned(),
        }],
        Vec::new(),
        Vec::new(),
    );
    let contracts = vec![
        ReferenceContract {
            declared_type: "Game.IReference".to_owned(),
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
        },
        ReferenceContract {
            declared_type: "Game.ReferenceB".to_owned(),
            implementers: vec![ReferenceImplementer {
                full_name: "Game.ReferenceB".to_owned(),
                type_id: TYPE_B,
            }],
        },
    ];
    let mut bindings = vec![
        ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: SCRIPT,
            field_name: "Root".to_owned(),
            role: ReferenceFieldRole::Fixed,
            contract_id: ReferenceContractId(0),
        },
        ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Reference,
            owner_type_id: TYPE_A,
            field_name: "Next".to_owned(),
            role: ReferenceFieldRole::Fixed,
            contract_id: ReferenceContractId(0),
        },
    ];
    for (field_name, role) in [
        ("Scalar", DynamicReferenceRole::Value),
        ("Array", DynamicReferenceRole::Element),
        ("List", DynamicReferenceRole::Element),
        ("Set", DynamicReferenceRole::Element),
    ] {
        bindings.push(ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Reference,
            owner_type_id: TYPE_A,
            field_name: field_name.to_owned(),
            role: ReferenceFieldRole::Dynamic {
                role,
                aggregate_path: None,
            },
            contract_id: ReferenceContractId(0),
        });
    }
    bindings.push(ReferenceBinding {
        owner_kind: SerializedTypeOwnerKind::Reference,
        owner_type_id: TYPE_A,
        field_name: "Lookup".to_owned(),
        role: ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Value,
            aggregate_path: Some("Child".to_owned()),
        },
        contract_id: ReferenceContractId(1),
    });
    bindings.push(ReferenceBinding {
        owner_kind: SerializedTypeOwnerKind::Reference,
        owner_type_id: TYPE_A,
        field_name: "Aggregates".to_owned(),
        role: ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Element,
            aggregate_path: Some("Child".to_owned()),
        },
        contract_id: ReferenceContractId(0),
    });
    crate::field_map::reflection::seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
        script_types: vec![script],
        reference_types: vec![type_a, type_b],
        reference_contracts: contracts,
        reference_bindings: bindings,
    })
    .expect("seal canonical reference-table fixture metadata")
}

fn schema() -> Arc<ReferenceSchema> {
    FieldMapResource::from_metadata(fixture_metadata()).reference_schema()
}

fn new_table() -> ScriptReferenceTable {
    ScriptReferenceTable::new(schema())
}

include!("mutation.rs");
include!("lifecycle.rs");
include!("schema.rs");
include!("reload.rs");
