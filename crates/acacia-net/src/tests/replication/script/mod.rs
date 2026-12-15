use std::collections::BTreeMap;
use std::num::{NonZeroU32, NonZeroU64};

use acacia_script_fields::field_map::{
    DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U32, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind,
    FieldBlobEntry, FieldEntry, FieldMapResource, ReplicationPolicy, reflection::canonical_network_schema_id,
    reflection::canonical_script_layout_fingerprint,
};
use {
    acacia_script_fields::{DynamicFieldValue, DynamicScriptFields},
    acacia_scripting_core::{CallbackMask, ScriptTypeId, ScriptTypeMap},
};

use super::super::entity::NetworkEntityId;
use super::super::schema::{MAX_SCRIPT_SCHEMA_ROWS, ScriptReplicationSchema, ScriptSchemaRow};
use super::super::wire::ReplicatedTypeId;
use super::requirements::{RequiredCompositionNode, compile_required_compositions};
use super::*;

mod catalog;
mod references;
mod snapshot;

const SCRIPT_TYPE_ID: u64 = 0x1020_3040_5060_7080;

fn string_payload(value: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(4 + value.len());
    bytes.extend_from_slice(&(value.len() as i32).to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
    bytes
}

fn composition_node(script_type_id: u64, required: Vec<u64>) -> RequiredCompositionNode {
    RequiredCompositionNode {
        identity_digest: script_type_id.rotate_left(17),
        required,
    }
}

fn script_entry(type_id: u64, replicated: bool) -> FieldBlobEntry {
    let replication = if replicated {
        ReplicationPolicy::replicated(true, false)
    } else {
        ReplicationPolicy::NONE
    };
    let mut entry = FieldBlobEntry {
        type_id,
        layout_fingerprint: 0,
        network_schema_id: 0,
        blob_size: 8,
        blob_alignment: 4,
        fields: vec![
            FieldEntry {
                former_names: Vec::new(),
                type_tag: DYNAMIC_TAG_I32,
                replication,
                ecs_offset: 0,
                name: "Health".to_owned(),
            },
            FieldEntry {
                former_names: Vec::new(),
                type_tag: DYNAMIC_TAG_I32,
                replication: ReplicationPolicy::NONE,
                ecs_offset: 4,
                name: "Local".to_owned(),
            },
        ],
        dynamic_fields: if replicated {
            vec![DynamicFieldEntry {
                former_names: Vec::new(),
                kind: DynamicFieldKind::Scalar,
                replication: ReplicationPolicy::replicated(false, false),
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "Name".to_owned(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }]
        } else {
            Vec::new()
        },
        default_blob: vec![0; 8],
        dynamic_defaults: Vec::<DynamicFieldDefault>::new(),
    };
    entry.layout_fingerprint = canonical_script_layout_fingerprint(&entry).unwrap();
    entry.network_schema_id = canonical_network_schema_id(&entry).unwrap();
    entry
}

fn type_map(entries: &[FieldBlobEntry]) -> ScriptTypeMap {
    let mut types = ScriptTypeMap::new();
    for (index, entry) in entries.iter().enumerate() {
        types.register(
            ScriptTypeId::from_raw_unchecked(entry.type_id),
            format!("Script{index}"),
            entry.layout_fingerprint,
            CallbackMask::NONE,
        );
        if entry.blob_size != 0 {
            types.register_field_blob(
                ScriptTypeId::from_raw_unchecked(entry.type_id),
                entry.blob_size as usize,
                entry.blob_alignment as usize,
                entry.blob_size as usize,
            );
        }
    }
    types
}

fn fixture() -> (ScriptReplicationCatalog, Vec<u8>, DynamicScriptFields) {
    let entry = script_entry(SCRIPT_TYPE_ID, true);
    let types = type_map(std::slice::from_ref(&entry));
    let field_map = FieldMapResource::from_entries(vec![entry]);
    let catalog = discover_script_replication_catalog(&field_map, &types).unwrap();
    let mut fixed = Vec::new();
    fixed.extend_from_slice(&120i32.to_le_bytes());
    fixed.extend_from_slice(&777i32.to_le_bytes());
    let mut dynamic = DynamicScriptFields::default();
    dynamic.set(
        SCRIPT_TYPE_ID,
        "Name".to_owned(),
        DynamicFieldValue::binary(string_payload("Acacia")),
    );
    (catalog, fixed, dynamic)
}

fn catalog_with_required_entry(required: FieldBlobEntry) -> ScriptReplicationCatalog {
    let root = script_entry(SCRIPT_TYPE_ID, true);
    let mut types = type_map(&[root.clone(), required.clone()]);
    types.set_required_components(
        ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE_ID),
        vec![ScriptTypeId::from_raw_unchecked(required.type_id)],
    );
    let field_map = FieldMapResource::from_entries(vec![root, required]);
    discover_script_replication_catalog(&field_map, &types).unwrap()
}

fn local_required_with_dynamic_defaults(dynamic_defaults: Vec<DynamicFieldDefault>) -> FieldBlobEntry {
    let mut required = script_entry(SCRIPT_TYPE_ID + 1, false);
    required.dynamic_fields = vec![
        DynamicFieldEntry {
            former_names: Vec::new(),
            kind: DynamicFieldKind::Scalar,
            replication: ReplicationPolicy::NONE,
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            name: "Alpha".to_owned(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        },
        DynamicFieldEntry {
            former_names: Vec::new(),
            kind: DynamicFieldKind::Scalar,
            replication: ReplicationPolicy::NONE,
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            name: "Zeta".to_owned(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        },
    ];
    required.dynamic_defaults = dynamic_defaults;
    required.layout_fingerprint = canonical_script_layout_fingerprint(&required).unwrap();
    required.network_schema_id = canonical_network_schema_id(&required).unwrap();
    required
}

fn extracted_snapshot() -> (ScriptReplicationCatalog, ScriptSnapshot) {
    let (catalog, fixed, dynamic) = fixture();
    let snapshot = extract_script_snapshot(
        &catalog,
        NetworkEntityId::new(7).unwrap(),
        SCRIPT_TYPE_ID,
        Some(&fixed),
        Some(&dynamic),
        None,
    )
    .unwrap();
    (catalog, snapshot)
}
