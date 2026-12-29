use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use acacia_api_desc::{FieldDescriptor, FieldType, ReferenceContract};
use acacia_node::{MAX_SERIALIZED_REFERENCE_ID, SerializedReferenceEntry, SerializedReferenceTable};
use acacia_script_fields::field_map::{
    FieldBlobEntry, FieldMapResource, SerializedTypeOwnerKind, blob_to_value_table, dynamic_binary_to_value,
    dynamic_value_to_binary,
};
use acacia_script_fields::{
    ReferenceEdgeSlot, ReferenceEdgeStorage, ReferenceId, ReferencePayload, ReferencePayloadRole,
    ReferenceRoleContract, ReferenceRoleReplacement, ReferenceSchema,
    encode_owner_payload_from_value as encode_owner_payload,
};

use super::command_state::EditorCommand;
use super::field_path::{
    ComponentArrayOp, array_at_path, default_value_for_type, resolve_leaf_type, set_field_path_value,
};
use super::field_values::{invalid_component_input, invalid_script_field};
use super::node_instance_overrides::{
    prune_overrides, read_override_delta, remove_override_owner, remove_override_owner_field, remove_override_refs,
    set_override_owner_field, set_override_owner_removed, set_override_owner_table, set_override_refs,
};
use super::node_instances::ExpansionMeta;
use super::script_field_defaults::{canonical_script_field_path, materialize_field_path, rename_former_script_keys};
use super::{DISABLED_COMPONENT_KEY, EditorState, EditorStateError};
use acacia_editor_protocol::field_path::{FieldPathSeg, parse_field_path};

#[path = "reference_field_commands/graph.rs"]
mod graph;
#[path = "reference_field_commands/mutations.rs"]
mod mutations;
#[path = "reference_field_commands/revert.rs"]
mod revert;
#[path = "reference_field_commands/revert_refs.rs"]
mod revert_refs;
#[path = "reference_field_commands/selection.rs"]
mod selection;
#[path = "reference_field_commands/snapshot_values.rs"]
mod snapshot_values;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SerializedReferenceTypeDefaults {
    pub full_name: String,
    pub type_id: u64,
    pub fixed: Vec<u8>,
    pub dynamic: BTreeMap<String, Vec<u8>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SerializedReferenceEditorMetadata {
    type_defaults: Vec<SerializedReferenceTypeDefaults>,
    owner_layouts: HashMap<u64, FieldBlobEntry>,
    schema: Arc<ReferenceSchema>,
}

impl SerializedReferenceEditorMetadata {
    pub fn from_field_map(field_map: &FieldMapResource) -> Self {
        let type_defaults = field_map
            .reference_types()
            .map(|entry| SerializedReferenceTypeDefaults {
                full_name: entry.full_name.clone(),
                type_id: entry.field_blob.type_id,
                fixed: entry.field_blob.default_blob.clone(),
                dynamic: entry
                    .field_blob
                    .dynamic_defaults
                    .iter()
                    .map(|default| (default.name.clone(), default.bytes.clone()))
                    .collect(),
            })
            .collect();
        let owner_layouts = field_map
            .script_types()
            .map(|entry| (entry.type_id, entry.clone()))
            .collect();
        Self {
            type_defaults,
            owner_layouts,
            schema: field_map.reference_schema(),
        }
    }

    pub fn type_defaults(&self) -> &[SerializedReferenceTypeDefaults] {
        &self.type_defaults
    }

    pub fn owner_layouts(&self) -> &HashMap<u64, FieldBlobEntry> {
        &self.owner_layouts
    }

    pub fn schema(&self) -> &Arc<ReferenceSchema> {
        &self.schema
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::state) enum DescriptorOwnerKind {
    Component,
    Script,
}

impl DescriptorOwnerKind {
    pub(in crate::state) fn is_script(self) -> bool {
        matches!(self, Self::Script)
    }

    pub(in crate::state) fn section(self) -> &'static str {
        match self {
            Self::Component => "components",
            Self::Script => "scripts",
        }
    }

    pub(in crate::state) fn removed_section(self) -> &'static str {
        match self {
            Self::Component => "removed_components",
            Self::Script => "removed_scripts",
        }
    }

    pub(in crate::state) fn owner_map(self, node: &super::Node) -> &acacia_binary::Table {
        match self {
            Self::Component => &node.components,
            Self::Script => &node.scripts,
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::state) enum ReferenceFieldOwner<'a> {
    Component(&'a str),
    Script(&'a str),
}

impl ReferenceFieldOwner<'_> {
    pub(in crate::state) fn kind(&self) -> DescriptorOwnerKind {
        match self {
            Self::Component(_) => DescriptorOwnerKind::Component,
            Self::Script(_) => DescriptorOwnerKind::Script,
        }
    }

    pub(in crate::state) fn name(&self) -> &str {
        match self {
            Self::Component(name) | Self::Script(name) => name,
        }
    }

    pub(in crate::state) fn section(&self) -> &'static str {
        self.kind().section()
    }

    pub(in crate::state) fn invalid(&self, field: &str, value: &str, message: impl Into<String>) -> EditorStateError {
        match self {
            Self::Component(component) => invalid_component_input(component, field, value, message),
            Self::Script(script) => invalid_script_field(script, field, value, message),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct EditorReferenceRole {
    pub(super) path: String,
    pub(super) target: u64,
    pub(super) storage: ReferenceEdgeStorage,
    pub(super) declared_type: String,
    pub(super) implementers: Vec<acacia_api_desc::ReferenceImplementer>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SerializedReferenceFieldValue {
    pub reference_id: u64,
    pub concrete_type_id: Option<u64>,
    pub declared_type: String,
}

pub(super) fn reference_role_display(role: &EditorReferenceRole, refs: &SerializedReferenceTable) -> String {
    if role.target == 0 {
        return "Not set".to_string();
    }
    let Some(entry) = refs.get(role.target) else {
        return format!("Missing RID {}", role.target);
    };
    role.implementers
        .iter()
        .find(|implementer| implementer.type_id == entry.type_id())
        .map(|implementer| implementer.full_name.clone())
        .unwrap_or_else(|| format!("Unsupported type {}", entry.type_id()))
}

pub(super) fn reference_role_variants(role: &EditorReferenceRole) -> Vec<String> {
    std::iter::once("Not set".to_string())
        .chain(
            role.implementers
                .iter()
                .map(|implementer| implementer.full_name.clone()),
        )
        .collect()
}

pub(super) fn reference_role_option_values(role: &EditorReferenceRole) -> Vec<String> {
    std::iter::once("0".to_string())
        .chain(
            role.implementers
                .iter()
                .map(|implementer| implementer.type_id.to_string()),
        )
        .collect()
}

fn enqueue_editor_reference_root(
    node: &super::Node,
    role: &EditorReferenceRole,
    roots: &mut VecDeque<u64>,
) -> Result<(), String> {
    if role.target == 0 {
        return Ok(());
    }
    let entry = node.refs.get(role.target).ok_or_else(|| {
        format!(
            "serialized-reference role {:?} targets missing RID {}",
            role.path, role.target
        )
    })?;
    if !role
        .implementers
        .iter()
        .any(|implementer| implementer.type_id == entry.type_id())
    {
        return Err(format!(
            "serialized-reference role {:?} targets RID {} with disallowed type ID {}",
            role.path,
            role.target,
            entry.type_id()
        ));
    }
    roots.push_back(role.target);
    Ok(())
}

impl EditorState {
    /// `path` naming `script`'s renamed fields by their current names.
    fn canonical_script_reference_path(&self, script: &str, path: &str) -> String {
        match self.find_script_behavior(script) {
            Some(behavior) => canonical_script_field_path(&behavior.descriptor.fields, path),
            None => path.to_string(),
        }
    }

    /// Move the values a script owner stores under former field keys to the fields' current
    /// names, so an edit reads and writes them there.
    fn rename_former_owner_keys(&self, node: &mut super::Node, owner: ReferenceFieldOwner<'_>) {
        if let ReferenceFieldOwner::Script(script) = owner
            && let Some(behavior) = self.find_script_behavior(script)
            && let Some(table) = node
                .scripts
                .get_mut(script)
                .and_then(acacia_binary::Value::as_table_mut)
        {
            rename_former_script_keys(table, &behavior.descriptor.fields);
        }
    }
}

fn owner_table<'a>(
    node: &'a super::Node,
    owner: ReferenceFieldOwner<'_>,
) -> Result<&'a acacia_binary::Table, EditorStateError> {
    match owner {
        ReferenceFieldOwner::Component(component) => node
            .components
            .get(component)
            .and_then(acacia_binary::Value::as_table)
            .ok_or_else(|| EditorStateError::ComponentNotAttached(component.to_string())),
        ReferenceFieldOwner::Script(script) => node
            .scripts
            .get(script)
            .and_then(acacia_binary::Value::as_table)
            .ok_or_else(|| EditorStateError::UnknownScript {
                script: script.to_string(),
            }),
    }
}

fn owner_table_mut<'a>(
    node: &'a mut super::Node,
    owner: ReferenceFieldOwner<'_>,
) -> Result<&'a mut acacia_binary::Table, EditorStateError> {
    match owner {
        ReferenceFieldOwner::Component(component) => node
            .components
            .get_mut(component)
            .and_then(acacia_binary::Value::as_table_mut)
            .ok_or_else(|| EditorStateError::ComponentNotAttached(component.to_string())),
        ReferenceFieldOwner::Script(script) => node
            .scripts
            .get_mut(script)
            .and_then(acacia_binary::Value::as_table_mut)
            .ok_or_else(|| EditorStateError::UnknownScript {
                script: script.to_string(),
            }),
    }
}

fn apply_replaced_role_to_table(
    layout: &FieldBlobEntry,
    slot: &ReferenceEdgeSlot,
    payload: &ReferencePayload,
    table: &mut acacia_binary::Table,
    segments: &[FieldPathSeg],
    root_type: &FieldType,
) -> Result<(), String> {
    ensure_root_value(table, root_type, segments)?;
    match slot {
        ReferenceEdgeSlot::Fixed { field, .. } => {
            let decoded = blob_to_value_table(payload.fixed(), &layout.fields);
            let value = decoded
                .get(field)
                .cloned()
                .ok_or_else(|| format!("fixed reference role {field:?} could not be decoded"))?;
            set_field_path_value(table, segments, value)
        }
        ReferenceEdgeSlot::Dynamic { field, .. } => {
            let field_layout = layout
                .dynamic_fields
                .iter()
                .find(|candidate| candidate.name == *field)
                .ok_or_else(|| format!("dynamic reference field {field:?} is absent"))?;
            let bytes = payload
                .dynamic()
                .get(field)
                .ok_or_else(|| format!("dynamic reference field {field:?} has no payload"))?;
            let value = dynamic_binary_to_value(bytes, field_layout)
                .ok_or_else(|| format!("dynamic reference field {field:?} could not be decoded"))?;
            set_table_path_value(table, field, expand_flattened_aggregate_paths(value)?)
        }
    }
}

fn expand_flattened_aggregate_paths(value: acacia_binary::Value) -> Result<acacia_binary::Value, String> {
    match value {
        acacia_binary::Value::Array(values) => values
            .into_iter()
            .map(expand_flattened_aggregate_paths)
            .collect::<Result<Vec<_>, _>>()
            .map(acacia_binary::Value::Array),
        acacia_binary::Value::Table(table) => {
            let mut expanded = acacia_binary::Table::new();
            for (path, value) in table {
                let value = expand_flattened_aggregate_paths(value)?;
                let segments = path.split('.').collect::<Vec<_>>();
                insert_expanded_aggregate_value(&mut expanded, &segments, value)?;
            }
            Ok(acacia_binary::Value::Table(expanded))
        }
        value => Ok(value),
    }
}

fn insert_expanded_aggregate_value(
    table: &mut acacia_binary::Table,
    segments: &[&str],
    value: acacia_binary::Value,
) -> Result<(), String> {
    let Some((head, tail)) = segments.split_first() else {
        return Err("aggregate field path is empty".to_string());
    };
    if tail.is_empty() {
        if table.insert((*head).to_string(), value).is_some() {
            return Err(format!("aggregate field path {head:?} is repeated"));
        }
        return Ok(());
    }
    let entry = table
        .entry((*head).to_string())
        .or_insert_with(|| acacia_binary::Value::Table(acacia_binary::Table::new()));
    let child = entry
        .as_table_mut()
        .ok_or_else(|| format!("aggregate field path {head:?} conflicts with a scalar leaf"))?;
    insert_expanded_aggregate_value(child, tail, value)
}

fn ensure_root_value(
    table: &mut acacia_binary::Table,
    root_type: &FieldType,
    segments: &[FieldPathSeg],
) -> Result<(), String> {
    let root = root_field_name(segments)?;
    if !table.contains_key(root) {
        table.insert(root.to_string(), default_value_for_type(root_type));
    }
    Ok(())
}

fn set_table_path_value(
    table: &mut acacia_binary::Table,
    path: &str,
    value: acacia_binary::Value,
) -> Result<(), String> {
    let segments = parse_field_path(path).ok_or_else(|| format!("malformed field path {path:?}"))?;
    if segments.len() == 1 {
        table.insert(path.to_string(), value);
        return Ok(());
    }
    set_field_path_value(table, &segments, value)
}

fn table_value<'a>(table: &'a acacia_binary::Table, path: &str) -> Option<&'a acacia_binary::Value> {
    if table.contains_key(path) {
        return table.get(path);
    }
    let (head, tail) = path.split_once('.')?;
    table_value(table.get(head)?.as_table()?, tail)
}

fn reference_role_path(role: &ReferencePayloadRole) -> String {
    match role.slot() {
        ReferenceEdgeSlot::Fixed { field, .. } => field.clone(),
        ReferenceEdgeSlot::Dynamic {
            field,
            index,
            aggregate_path,
        } => {
            let mut path = field.clone();
            if let Some(index) = index {
                path.push_str(&format!("[{index}]"));
            }
            if role.storage() == ReferenceEdgeStorage::DictionaryValue {
                path.push_str(".Value");
            }
            if let Some(aggregate_path) = aggregate_path {
                path.push('.');
                path.push_str(aggregate_path);
            }
            path
        }
    }
}

fn root_field_name(segments: &[FieldPathSeg]) -> Result<&str, String> {
    match segments.first() {
        Some(FieldPathSeg::Key(name)) => Ok(name),
        _ => Err("field path must start with a field name".to_string()),
    }
}

fn validate_descriptor_contract(
    descriptor: &ReferenceContract,
    metadata: &ReferenceRoleContract,
    schema: &ReferenceSchema,
) -> Result<(), String> {
    let mut descriptor_implementers = descriptor
        .implementers
        .iter()
        .map(|implementer| (implementer.type_id, implementer.full_name.as_str()))
        .collect::<Vec<_>>();
    descriptor_implementers.sort_unstable();
    let metadata_implementers = metadata
        .implementations()
        .map(|implementer| {
            let type_id = implementer.concrete_type_id();
            (type_id, schema.reference_type_name(type_id).unwrap_or(""))
        })
        .collect::<Vec<_>>();
    if descriptor.declared_type != metadata.declared_type() || descriptor_implementers != metadata_implementers {
        return Err(format!(
            "descriptor reference contract {} does not match authoritative field-map contract {}",
            descriptor.declared_type,
            metadata.declared_type()
        ));
    }
    Ok(())
}

fn validate_collection_role_contracts(
    root: &str,
    root_type: &FieldType,
    roles: &[ReferencePayloadRole],
    schema: &ReferenceSchema,
    refs: &SerializedReferenceTable,
) -> Result<(), String> {
    for role in roles
        .iter()
        .filter(|role| role_path_belongs_to_root(&reference_role_path(role), root))
    {
        let path = reference_role_path(role);
        let segments = parse_field_path(&path)
            .ok_or_else(|| format!("authoritative reference role has malformed path {path:?}"))?;
        let descriptor = match resolve_leaf_type(root_type, &segments[1..]) {
            Some(FieldType::Reference { contract }) => contract,
            _ => {
                return Err(format!(
                    "authoritative reference role {path:?} has no matching descriptor leaf"
                ));
            }
        };
        validate_descriptor_contract(descriptor, role.contract(), schema)?;
        let target = role.target().value();
        if target == 0 {
            continue;
        }
        let entry = refs
            .get(target)
            .ok_or_else(|| format!("reference role {path:?} targets missing RID {target}"))?;
        if !role.contract().accepts(entry.type_id()) {
            return Err(format!(
                "reference role {path:?} targets RID {target} with disallowed type ID {}",
                entry.type_id()
            ));
        }
    }
    Ok(())
}

pub(in crate::state) fn role_path_belongs_to_root(path: &str, root: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|tail| tail.starts_with('.') || tail.starts_with('['))
}

fn lowest_unused_rid(
    table: &SerializedReferenceTable,
    reserved: Option<&SerializedReferenceTable>,
) -> Result<u64, String> {
    (1..=MAX_SERIALIZED_REFERENCE_ID)
        .find(|rid| table.get(*rid).is_none() && reserved.is_none_or(|source| source.get(*rid).is_none()))
        .ok_or_else(|| "serialized-reference RID space is exhausted".to_string())
}

pub(in crate::state) fn restore_missing_baseline_refs(
    table: &mut SerializedReferenceTable,
    baseline: &SerializedReferenceTable,
) -> Result<(), String> {
    for (rid, entry) in baseline.entries() {
        if table.get(rid).is_none() {
            table.insert(rid, entry.clone()).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}
