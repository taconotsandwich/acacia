use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use acacia_api_desc::{FieldDescriptor, FieldType, ReferenceContract};
use acacia_node::{
    SerializedReferenceEntry, SerializedReferenceTable, MAX_SERIALIZED_REFERENCE_ID,
};
use acacia_scripting_core::field_map::{
    blob_to_toml, dynamic_binary_to_toml, dynamic_toml_to_binary, FieldBlobEntry, FieldMapResource,
    SerializedTypeOwnerKind,
};
use acacia_scripting_core::{
    encode_owner_payload_from_toml as encode_owner_payload, ReferenceEdgeSlot,
    ReferenceEdgeStorage, ReferenceId, ReferencePayload, ReferencePayloadRole,
    ReferenceRoleContract, ReferenceRoleReplacement, ReferenceSchema,
};

use super::command_state::EditorCommand;
use super::field_path::{
    array_at_path, default_toml_for_type, parse_field_path, resolve_leaf_type,
    set_field_path_value, ComponentArrayOp, FieldPathSeg,
};
use super::field_values::{invalid_component_input, invalid_script_field};
use super::node_instance_overrides::{
    prune_overrides, remove_override_owner, remove_override_owner_field, remove_override_refs,
    set_override_owner_field, set_override_owner_removed, set_override_owner_table,
    set_override_refs,
};
use super::node_instances::ExpansionMeta;
use super::{EditorState, EditorStateError, DISABLED_COMPONENT_KEY};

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

#[derive(Clone, Copy)]
enum ReferenceFieldOwner<'a> {
    Component(&'a str),
    Script(&'a str),
}

impl ReferenceFieldOwner<'_> {
    fn name(&self) -> &str {
        match self {
            Self::Component(name) | Self::Script(name) => name,
        }
    }

    fn section(&self) -> &'static str {
        match self {
            Self::Component(_) => "components",
            Self::Script(_) => "scripts",
        }
    }

    fn invalid(&self, field: &str, value: &str, message: impl Into<String>) -> EditorStateError {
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
pub(crate) struct SerializedReferenceFieldValue {
    pub(crate) reference_id: u64,
    pub(crate) concrete_type_id: Option<u64>,
    pub(crate) declared_type: String,
}

pub(super) fn reference_role_display(
    role: &EditorReferenceRole,
    refs: &SerializedReferenceTable,
) -> String {
    if role.target == 0 {
        return "None".to_string();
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
    std::iter::once("None".to_string())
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

impl EditorState {
    pub fn set_reference_editor_metadata(&mut self, metadata: SerializedReferenceEditorMetadata) {
        self.reference_type_defaults = metadata
            .type_defaults
            .into_iter()
            .map(|entry| (entry.type_id, entry))
            .collect();
        self.reference_owner_layouts = metadata.owner_layouts;
        self.reference_schema = Some(metadata.schema);
    }

    pub fn validate_and_sweep_reference_graphs(&mut self) -> Result<(), EditorStateError> {
        self.rebuild_expanded();
        let mut next_nodes = self.nodes.clone();
        for node in next_nodes.iter_mut().filter(|node| node.instance.is_none()) {
            self.sweep_unreachable_references(node).map_err(|message| {
                EditorStateError::InvalidReferenceGraph {
                    node_id: node.id.clone(),
                    message,
                }
            })?;
        }

        let instance_nodes = self
            .expanded_nodes
            .iter()
            .filter_map(|node| {
                self.expansion
                    .get(&node.id)
                    .cloned()
                    .map(|meta| (node.clone(), meta))
            })
            .collect::<Vec<_>>();
        for (mut effective, meta) in instance_nodes {
            self.sweep_unreachable_references(&mut effective)
                .map_err(|message| EditorStateError::InvalidReferenceGraph {
                    node_id: effective.id.clone(),
                    message,
                })?;
            let root = next_nodes
                .iter_mut()
                .find(|node| node.id == meta.instance_root_id)
                .ok_or_else(|| EditorStateError::InvalidNodeId(meta.instance_root_id.clone()))?;
            let mut overrides = root.overrides.clone().unwrap_or_default();
            if effective.refs == meta.source_baseline_refs {
                remove_override_refs(&mut overrides, &meta.source_node_key);
            } else {
                let refs = toml::Value::try_from(effective.refs).map_err(|error| {
                    EditorStateError::InvalidReferenceGraph {
                        node_id: meta.instance_root_id.clone(),
                        message: format!("serialized-reference override: {error}"),
                    }
                })?;
                set_override_refs(&mut overrides, &meta.source_node_key, refs);
            }
            prune_overrides(&mut overrides);
            root.overrides = (!overrides.is_empty()).then_some(overrides);
            root.refresh_inspector_fields();
        }

        if next_nodes != self.nodes {
            self.nodes = next_nodes;
            self.rebuild_expanded();
        }
        Ok(())
    }

    pub fn set_node_component_reference_type(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        type_id: Option<u64>,
    ) -> Result<(), EditorStateError> {
        self.set_node_reference_type(
            node_id,
            ReferenceFieldOwner::Component(component),
            field,
            type_id,
        )
    }

    pub fn set_node_script_reference_type(
        &mut self,
        node_id: &str,
        script: &str,
        field: &str,
        type_id: Option<u64>,
    ) -> Result<(), EditorStateError> {
        self.set_node_reference_type(node_id, ReferenceFieldOwner::Script(script), field, type_id)
    }

    pub(crate) fn component_reference_value(
        &self,
        node_id: &str,
        component: &str,
        field: &str,
    ) -> Result<SerializedReferenceFieldValue, EditorStateError> {
        let node = self
            .expanded_nodes
            .iter()
            .find(|node| node.id == node_id)
            .or_else(|| self.nodes.iter().find(|node| node.id == node_id))
            .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        let role = self
            .component_reference_roles(node, component)?
            .into_iter()
            .find(|role| role.path == field)
            .ok_or_else(|| {
                invalid_component_input(
                    component,
                    field,
                    "",
                    "field-map metadata has no serialized-reference role at this path",
                )
            })?;
        Ok(SerializedReferenceFieldValue {
            reference_id: role.target,
            concrete_type_id: (role.target != 0)
                .then(|| {
                    node.refs
                        .get(role.target)
                        .map(SerializedReferenceEntry::type_id)
                })
                .flatten(),
            declared_type: role.declared_type,
        })
    }

    pub(super) fn mutate_node_component_reference_collection(
        &mut self,
        node_id: &str,
        component: &str,
        path: &str,
        element_type: &FieldType,
        op: ComponentArrayOp,
    ) -> Result<(), EditorStateError> {
        self.mutate_node_reference_collection(
            node_id,
            ReferenceFieldOwner::Component(component),
            path,
            element_type,
            op,
        )
    }

    pub(super) fn mutate_node_script_reference_collection(
        &mut self,
        node_id: &str,
        script: &str,
        path: &str,
        element_type: &FieldType,
        op: ComponentArrayOp,
    ) -> Result<(), EditorStateError> {
        self.mutate_node_reference_collection(
            node_id,
            ReferenceFieldOwner::Script(script),
            path,
            element_type,
            op,
        )
    }

    pub(super) fn try_remove_instance_component_with_reference_graph(
        &mut self,
        node_id: &str,
        component: &str,
    ) -> Result<bool, EditorStateError> {
        self.try_change_instance_owner_with_reference_graph(
            node_id,
            ReferenceFieldOwner::Component(component),
            None,
            "removed_components",
            "Remove",
        )
    }

    pub(super) fn try_reset_instance_component_with_reference_graph(
        &mut self,
        node_id: &str,
        component: &str,
        replacement: toml::Table,
    ) -> Result<bool, EditorStateError> {
        self.try_change_instance_owner_with_reference_graph(
            node_id,
            ReferenceFieldOwner::Component(component),
            Some(replacement),
            "removed_components",
            "Reset",
        )
    }

    pub(super) fn try_detach_instance_script_with_reference_graph(
        &mut self,
        node_id: &str,
        script: &str,
    ) -> Result<bool, EditorStateError> {
        self.try_change_instance_owner_with_reference_graph(
            node_id,
            ReferenceFieldOwner::Script(script),
            None,
            "removed_scripts",
            "Detach",
        )
    }

    fn try_change_instance_owner_with_reference_graph(
        &mut self,
        node_id: &str,
        owner: ReferenceFieldOwner<'_>,
        replacement: Option<toml::Table>,
        structural_field: &str,
        verb: &str,
    ) -> Result<bool, EditorStateError> {
        let Some(meta) = self.expansion.get(node_id).cloned() else {
            return Ok(false);
        };
        let mut effective = self
            .expanded_nodes
            .iter()
            .find(|node| node.id == node_id)
            .cloned()
            .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        let owners = match owner {
            ReferenceFieldOwner::Component(_) => &mut effective.components,
            ReferenceFieldOwner::Script(_) => &mut effective.scripts,
        };
        if !owners.contains_key(owner.name()) {
            return Err(match owner {
                ReferenceFieldOwner::Component(component) => {
                    EditorStateError::ComponentNotAttached(component.to_string())
                }
                ReferenceFieldOwner::Script(script) => EditorStateError::UnknownScript {
                    script: script.to_string(),
                },
            });
        }
        match &replacement {
            Some(table) => {
                owners.insert(owner.name().to_string(), toml::Value::Table(table.clone()));
            }
            None => {
                owners.remove(owner.name());
            }
        }
        self.sweep_unreachable_references(&mut effective)
            .map_err(|message| owner.invalid("", "", message))?;

        let root_index = self
            .nodes
            .iter()
            .position(|node| node.id == meta.instance_root_id)
            .ok_or_else(|| EditorStateError::InvalidNodeId(meta.instance_root_id.clone()))?;
        let mut overrides = self.nodes[root_index].overrides.clone().unwrap_or_default();
        let removed = replacement.is_none();
        set_override_owner_removed(
            &mut overrides,
            &meta.source_node_key,
            structural_field,
            owner.name(),
            removed,
        );
        match replacement {
            None => remove_override_owner(
                &mut overrides,
                &meta.source_node_key,
                owner.section(),
                owner.name(),
            ),
            Some(table) => {
                let baseline = match owner {
                    ReferenceFieldOwner::Component(_) => &meta.source_baseline_components,
                    ReferenceFieldOwner::Script(_) => &meta.source_baseline_scripts,
                }
                .get(owner.name())
                .and_then(toml::Value::as_table);
                if baseline == Some(&table) {
                    remove_override_owner(
                        &mut overrides,
                        &meta.source_node_key,
                        owner.section(),
                        owner.name(),
                    );
                } else {
                    set_override_owner_table(
                        &mut overrides,
                        &meta.source_node_key,
                        owner.section(),
                        owner.name(),
                        table,
                    );
                }
            }
        }
        if effective.refs == meta.source_baseline_refs {
            remove_override_refs(&mut overrides, &meta.source_node_key);
        } else {
            let refs = toml::Value::try_from(effective.refs).map_err(|error| {
                owner.invalid("", "", format!("serialized-reference override: {error}"))
            })?;
            set_override_refs(&mut overrides, &meta.source_node_key, refs);
        }
        prune_overrides(&mut overrides);
        let next_overrides = (!overrides.is_empty()).then_some(overrides);
        if next_overrides == self.nodes[root_index].overrides {
            return Ok(true);
        }
        let mut next_root = self.nodes[root_index].clone();
        next_root.overrides = next_overrides;
        next_root.refresh_inspector_fields();
        let label_name = self.nodes[root_index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[root_index] = next_root;
        after.viewport_status = format!("{verb} {label_name} {}.", owner.name());
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("{verb} {label_name} {}", owner.name()),
            before: self.current_world_state(),
            after,
        });
        Ok(true)
    }

    fn mutate_node_reference_collection(
        &mut self,
        node_id: &str,
        owner: ReferenceFieldOwner<'_>,
        path: &str,
        element_type: &FieldType,
        op: ComponentArrayOp,
    ) -> Result<(), EditorStateError> {
        let segments = parse_field_path(path)
            .ok_or_else(|| owner.invalid(path, "", "malformed collection field path"))?;
        let root =
            root_field_name(&segments).map_err(|message| owner.invalid(path, "", message))?;
        let root_type = self.reference_root_type(owner, path, &segments)?;
        let meta = self.expansion.get(node_id).cloned();
        let current = if meta.is_some() {
            self.expanded_nodes
                .iter()
                .find(|node| node.id == node_id)
                .cloned()
        } else {
            self.nodes.iter().find(|node| node.id == node_id).cloned()
        }
        .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        let owner_type_id = self.serialized_owner_type_id(owner)?;
        let layout = self
            .reference_owner_layouts
            .get(&owner_type_id)
            .cloned()
            .ok_or_else(|| owner.invalid(path, "", "field-map owner layout is unavailable"))?;
        let dynamic_layout = layout
            .dynamic_fields
            .iter()
            .filter(|field| {
                field.name == path
                    || path
                        .strip_prefix(&field.name)
                        .is_some_and(|tail| tail.starts_with('.') || tail.starts_with('['))
            })
            .max_by_key(|field| field.name.len())
            .cloned()
            .ok_or_else(|| {
                owner.invalid(
                    path,
                    "",
                    "reference collection is absent from the authoritative dynamic layout",
                )
            })?;
        let schema = self
            .reference_schema
            .clone()
            .ok_or_else(|| owner.invalid(path, "", "field-map reference schema is unavailable"))?;
        let mut next = current.clone();
        {
            let table = owner_table_mut(&mut next, owner)?;
            if segments.len() == 1 && !table.contains_key(root) {
                table.insert(root.to_string(), toml::Value::Array(Vec::new()));
            }
            let array = array_at_path(table, &segments)
                .map_err(|message| owner.invalid(path, "", message))?;
            match op {
                ComponentArrayOp::Insert => array.push(default_toml_for_type(element_type)),
                ComponentArrayOp::Remove(index) => {
                    if index >= array.len() {
                        return Err(owner.invalid(path, "", "collection index is out of bounds"));
                    }
                    array.remove(index);
                }
                ComponentArrayOp::Move { from, to } => {
                    if from >= array.len() || to >= array.len() {
                        return Err(owner.invalid(path, "", "collection index is out of bounds"));
                    }
                    let value = array.remove(from);
                    array.insert(to, value);
                }
            }
            let authored = table_value(table, &dynamic_layout.name)
                .ok_or_else(|| owner.invalid(path, "", "collection root is absent"))?;
            let bytes = dynamic_toml_to_binary(authored, &dynamic_layout).ok_or_else(|| {
                owner.invalid(
                    path,
                    "",
                    "collection edit violates its authoritative dynamic layout",
                )
            })?;
            let canonical = dynamic_binary_to_toml(&bytes, &dynamic_layout).ok_or_else(|| {
                owner.invalid(
                    path,
                    "",
                    "canonical collection payload could not be decoded",
                )
            })?;
            set_table_path_value(
                table,
                &dynamic_layout.name,
                expand_flattened_aggregate_paths(canonical)
                    .map_err(|message| owner.invalid(path, "", message))?,
            )
            .map_err(|message| owner.invalid(path, "", message))?;
        }
        let payload = encode_owner_payload(&layout, owner_table(&next, owner)?)
            .map_err(|message| owner.invalid(path, "", message))?;
        let roles = schema
            .owner_payload_reference_roles(SerializedTypeOwnerKind::Script, owner_type_id, &payload)
            .map_err(|error| owner.invalid(path, "", error.to_string()))?;
        validate_collection_role_contracts(
            &dynamic_layout.name,
            &root_type,
            &roles,
            &schema,
            &next.refs,
        )
        .map_err(|message| owner.invalid(path, "", message))?;
        self.sweep_unreachable_references(&mut next)
            .map_err(|message| owner.invalid(path, "", message))?;
        if next.components == current.components
            && next.scripts == current.scripts
            && next.refs == current.refs
        {
            return Ok(());
        }
        next.refresh_inspector_fields();
        match meta {
            None => self.commit_plain_reference_edit(node_id, owner, path, next),
            Some(meta) => {
                self.commit_instance_reference_edit(owner, path, next, &meta, &segments, "Override")
            }
        }
    }

    fn set_node_reference_type(
        &mut self,
        node_id: &str,
        owner: ReferenceFieldOwner<'_>,
        field: &str,
        type_id: Option<u64>,
    ) -> Result<(), EditorStateError> {
        let selected_value = type_id.unwrap_or(0).to_string();
        let segments = parse_field_path(field).ok_or_else(|| {
            owner.invalid(
                field,
                &selected_value,
                "malformed serialized-reference field path",
            )
        })?;
        let descriptor_root_type = self.reference_root_type(owner, field, &segments)?;
        let descriptor_contract = match resolve_leaf_type(&descriptor_root_type, &segments[1..]) {
            Some(FieldType::Reference { contract }) => contract,
            _ => {
                return Err(owner.invalid(
                    field,
                    "",
                    "field path does not resolve to a serialized-reference role",
                ))
            }
        };
        let meta = self.expansion.get(node_id).cloned();
        let current_node = if meta.is_some() {
            self.expanded_nodes
                .iter()
                .find(|node| node.id == node_id)
                .cloned()
        } else {
            self.nodes.iter().find(|node| node.id == node_id).cloned()
        }
        .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        let owner_type_id = self.serialized_owner_type_id(owner)?;
        let layout = self
            .reference_owner_layouts
            .get(&owner_type_id)
            .cloned()
            .ok_or_else(|| {
                owner.invalid(
                    field,
                    &selected_value,
                    format!(
                        "field-map metadata has no serialized owner layout for type ID {owner_type_id}"
                    ),
                )
            })?;
        let schema = self.reference_schema.clone().ok_or_else(|| {
            owner.invalid(
                field,
                &selected_value,
                "field-map metadata has no serialized-reference schema",
            )
        })?;
        let current_table = owner_table(&current_node, owner)?;
        let payload = encode_owner_payload(&layout, current_table).map_err(|message| {
            owner.invalid(
                field,
                &selected_value,
                format!("invalid owner payload: {message}"),
            )
        })?;
        let roles = schema
            .owner_payload_reference_roles(SerializedTypeOwnerKind::Script, owner_type_id, &payload)
            .map_err(|error| owner.invalid(field, &selected_value, error.to_string()))?;
        let role = roles
            .iter()
            .find(|role| reference_role_path(role) == field)
            .ok_or_else(|| {
                owner.invalid(
                    field,
                    &selected_value,
                    "field-map metadata has no serialized-reference role at this path",
                )
            })?;
        validate_descriptor_contract(descriptor_contract, role.contract(), &schema)
            .map_err(|message| owner.invalid(field, &selected_value, message))?;
        if let Some(type_id) = type_id {
            if type_id != 0 && !role.contract().accepts(type_id) {
                return Err(owner.invalid(
                    field,
                    &selected_value,
                    format!(
                        "serialized-reference type ID {type_id} is not an implementer of {}",
                        role.contract().declared_type()
                    ),
                ));
            }
        }

        let current_rid = role.target().get();
        let same_selection = if let Some(type_id) = type_id {
            if type_id == 0 {
                return Err(owner.invalid(
                    field,
                    &selected_value,
                    "concrete serialized-reference type ID zero is invalid; select null explicitly",
                ));
            }
            current_rid != 0
                && current_node
                    .refs
                    .get(current_rid)
                    .is_some_and(|entry| entry.type_id() == type_id)
        } else {
            current_rid == 0
        };
        if same_selection {
            let mut swept = current_node.clone();
            self.sweep_unreachable_references(&mut swept)
                .map_err(|message| owner.invalid(field, &selected_value, message))?;
            if swept.refs == current_node.refs {
                return Ok(());
            }
            swept.refresh_inspector_fields();
            return match meta {
                None => self.commit_plain_reference_edit(node_id, owner, field, swept),
                Some(meta) => self
                    .commit_instance_reference_edit(owner, field, swept, &meta, &segments, "Clean"),
            };
        }

        let mut next_node = current_node.clone();
        self.sweep_unreachable_references(&mut next_node)
            .map_err(|message| owner.invalid(field, &selected_value, message))?;
        let replacement = match type_id {
            None => ReferenceRoleReplacement::Null,
            Some(type_id) => {
                let defaults = self.reference_type_defaults.get(&type_id).ok_or_else(|| {
                    owner.invalid(
                        field,
                        &selected_value,
                        format!(
                            "field-map metadata has no authoritative defaults for serialized-reference type ID {type_id}"
                        ),
                    )
                })?;
                let expected_name = schema.reference_type_name(type_id).ok_or_else(|| {
                    owner.invalid(
                        field,
                        &selected_value,
                        format!("field-map metadata has no concrete reference type {type_id}"),
                    )
                })?;
                if defaults.full_name != expected_name {
                    return Err(owner.invalid(
                        field,
                        &selected_value,
                        format!(
                            "field-map metadata type ID {type_id} names {}, but the reference schema names {expected_name}",
                            defaults.full_name
                        ),
                    ));
                }
                let rid = lowest_unused_rid(&next_node.refs)
                    .map_err(|message| owner.invalid(field, &selected_value, message))?;
                let entry = SerializedReferenceEntry::new(
                    type_id,
                    defaults.fixed.clone(),
                    defaults.dynamic.clone(),
                )
                .map_err(|message| owner.invalid(field, &selected_value, message))?;
                next_node
                    .refs
                    .insert(rid, entry)
                    .map_err(|message| owner.invalid(field, &selected_value, message))?;
                ReferenceRoleReplacement::Reference {
                    id: ReferenceId::new(rid).map_err(|error| {
                        owner.invalid(field, &selected_value, error.to_string())
                    })?,
                    concrete_type_id: type_id,
                }
            }
        };
        let replaced = schema
            .replace_owner_payload_reference(
                SerializedTypeOwnerKind::Script,
                owner_type_id,
                &payload,
                role.slot(),
                replacement,
            )
            .map_err(|error| owner.invalid(field, &selected_value, error.to_string()))?;
        let next_table = owner_table_mut(&mut next_node, owner)?;
        apply_replaced_role_to_table(
            &layout,
            role.slot(),
            &replaced,
            next_table,
            &segments,
            &descriptor_root_type,
        )
        .map_err(|message| owner.invalid(field, &selected_value, message))?;
        self.sweep_unreachable_references(&mut next_node)
            .map_err(|message| owner.invalid(field, &selected_value, message))?;
        next_node.refresh_inspector_fields();

        match meta {
            None => self.commit_plain_reference_edit(node_id, owner, field, next_node),
            Some(meta) => self.commit_instance_reference_edit(
                owner, field, next_node, &meta, &segments, "Override",
            ),
        }
    }

    pub(super) fn try_revert_instance_component_reference(
        &mut self,
        entity: &str,
        component: &str,
        field: &str,
    ) -> Result<bool, EditorStateError> {
        let Some(segments) = parse_field_path(field) else {
            return Ok(false);
        };
        let owner = ReferenceFieldOwner::Component(component);
        let Ok(root_type) = self.reference_root_type(owner, field, &segments) else {
            return Ok(false);
        };
        if !matches!(
            resolve_leaf_type(&root_type, &segments[1..]),
            Some(FieldType::Reference { .. })
        ) {
            return Ok(false);
        }
        let meta = self
            .expansion
            .get(entity)
            .cloned()
            .ok_or(EditorStateError::NoSelectedNode)?;
        let current = self
            .expanded_nodes
            .iter()
            .find(|node| node.id == entity)
            .cloned()
            .ok_or_else(|| EditorStateError::InvalidNodeId(entity.to_string()))?;
        let mut baseline = current.clone();
        baseline.components = meta.source_baseline_components.clone();
        baseline.scripts = meta.source_baseline_scripts.clone();
        baseline.refs = meta.source_baseline_refs.clone();
        let owner_type_id = self.serialized_owner_type_id(owner)?;
        let layout = self
            .reference_owner_layouts
            .get(&owner_type_id)
            .cloned()
            .ok_or_else(|| owner.invalid(field, "", "field-map owner layout is unavailable"))?;
        let schema = self
            .reference_schema
            .clone()
            .ok_or_else(|| owner.invalid(field, "", "field-map reference schema is unavailable"))?;
        let current_payload = encode_owner_payload(&layout, owner_table(&current, owner)?)
            .map_err(|message| owner.invalid(field, "", message))?;
        let baseline_payload = encode_owner_payload(&layout, owner_table(&baseline, owner)?)
            .map_err(|message| owner.invalid(field, "", message))?;
        let current_roles = schema
            .owner_payload_reference_roles(
                SerializedTypeOwnerKind::Script,
                owner_type_id,
                &current_payload,
            )
            .map_err(|error| owner.invalid(field, "", error.to_string()))?;
        let baseline_roles = schema
            .owner_payload_reference_roles(
                SerializedTypeOwnerKind::Script,
                owner_type_id,
                &baseline_payload,
            )
            .map_err(|error| owner.invalid(field, "", error.to_string()))?;
        let current_role = current_roles
            .iter()
            .find(|role| reference_role_path(role) == field)
            .ok_or_else(|| owner.invalid(field, "", "current payload has no reference role"))?;
        let baseline_role = baseline_roles
            .iter()
            .find(|role| reference_role_path(role) == field)
            .ok_or_else(|| owner.invalid(field, "", "baseline payload has no reference role"))?;
        let replacement = if baseline_role.target().is_null() {
            ReferenceRoleReplacement::Null
        } else {
            let target = baseline_role.target().get();
            let concrete_type_id = baseline
                .refs
                .get(target)
                .map(SerializedReferenceEntry::type_id)
                .ok_or_else(|| {
                    owner.invalid(
                        field,
                        "",
                        format!("baseline reference role targets missing RID {target}"),
                    )
                })?;
            ReferenceRoleReplacement::Reference {
                id: baseline_role.target(),
                concrete_type_id,
            }
        };
        let replaced = schema
            .replace_owner_payload_reference(
                SerializedTypeOwnerKind::Script,
                owner_type_id,
                &current_payload,
                current_role.slot(),
                replacement,
            )
            .map_err(|error| owner.invalid(field, "", error.to_string()))?;
        let mut next = current;
        apply_replaced_role_to_table(
            &layout,
            current_role.slot(),
            &replaced,
            owner_table_mut(&mut next, owner)?,
            &segments,
            &root_type,
        )
        .map_err(|message| owner.invalid(field, "", message))?;
        self.sweep_unreachable_references(&mut next)
            .map_err(|message| owner.invalid(field, "", message))?;
        next.refresh_inspector_fields();
        self.commit_instance_reference_edit(owner, field, next, &meta, &segments, "Revert")?;
        Ok(true)
    }

    pub(super) fn component_reference_roles(
        &self,
        node: &super::Node,
        component: &str,
    ) -> Result<Vec<EditorReferenceRole>, EditorStateError> {
        self.owner_reference_roles(node, ReferenceFieldOwner::Component(component))
    }

    pub(super) fn script_reference_roles(
        &self,
        node: &super::Node,
        script: &str,
    ) -> Result<Vec<EditorReferenceRole>, EditorStateError> {
        self.owner_reference_roles(node, ReferenceFieldOwner::Script(script))
    }

    pub(super) fn component_reference_collection_paths(
        &self,
        component: &str,
    ) -> Result<Vec<String>, EditorStateError> {
        self.owner_reference_collection_paths(ReferenceFieldOwner::Component(component))
    }

    pub(super) fn script_reference_collection_paths(
        &self,
        script: &str,
    ) -> Result<Vec<String>, EditorStateError> {
        self.owner_reference_collection_paths(ReferenceFieldOwner::Script(script))
    }

    fn owner_reference_collection_paths(
        &self,
        owner: ReferenceFieldOwner<'_>,
    ) -> Result<Vec<String>, EditorStateError> {
        let owner_type_id = self.serialized_owner_type_id(owner)?;
        let layout = self
            .reference_owner_layouts
            .get(&owner_type_id)
            .ok_or_else(|| owner.invalid("", "", "field-map owner layout is unavailable"))?;
        Ok(layout
            .dynamic_fields
            .iter()
            .filter(|field| {
                field.kind != acacia_scripting_core::field_map::DynamicFieldKind::Scalar
                    && field.contains_reference_rid()
            })
            .map(|field| field.name.clone())
            .collect())
    }

    fn owner_reference_roles(
        &self,
        node: &super::Node,
        owner: ReferenceFieldOwner<'_>,
    ) -> Result<Vec<EditorReferenceRole>, EditorStateError> {
        let owner_type_id = self.serialized_owner_type_id(owner)?;
        let layout = self
            .reference_owner_layouts
            .get(&owner_type_id)
            .ok_or_else(|| owner.invalid("", "", "field-map owner layout is unavailable"))?;
        let schema = self
            .reference_schema
            .as_ref()
            .ok_or_else(|| owner.invalid("", "", "field-map reference schema is unavailable"))?;
        let payload = encode_owner_payload(layout, owner_table(node, owner)?)
            .map_err(|message| owner.invalid("", "", message))?;
        schema
            .owner_payload_reference_roles(SerializedTypeOwnerKind::Script, owner_type_id, &payload)
            .map_err(|error| owner.invalid("", "", error.to_string()))
            .map(|roles| {
                roles
                    .into_iter()
                    .map(|role| {
                        let mut implementers = role
                            .contract()
                            .implementations()
                            .map(|implementation| {
                                let type_id = implementation.concrete_type_id();
                                acacia_api_desc::ReferenceImplementer {
                                    full_name: schema
                                        .reference_type_name(type_id)
                                        .unwrap_or("<unknown reference type>")
                                        .to_string(),
                                    type_id,
                                }
                            })
                            .collect::<Vec<_>>();
                        implementers.sort_by(|left, right| {
                            left.full_name
                                .cmp(&right.full_name)
                                .then_with(|| left.type_id.cmp(&right.type_id))
                        });
                        EditorReferenceRole {
                            path: reference_role_path(&role),
                            target: role.target().get(),
                            storage: role.storage(),
                            declared_type: role.contract().declared_type().to_string(),
                            implementers,
                        }
                    })
                    .collect()
            })
    }

    fn serialized_owner_type_id(
        &self,
        owner: ReferenceFieldOwner<'_>,
    ) -> Result<u64, EditorStateError> {
        match owner {
            ReferenceFieldOwner::Script(script) => self
                .find_script_behavior(script)
                .map(|behavior| behavior.type_id)
                .ok_or_else(|| EditorStateError::MissingScriptBehavior(script.to_string())),
            ReferenceFieldOwner::Component(component) => {
                let descriptor = self
                    .find_component_descriptor(component)
                    .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
                let full_name = descriptor
                    .key
                    .as_str()
                    .strip_prefix("script://GameAssembly/")
                    .ok_or_else(|| {
                        owner.invalid(
                            "",
                            "",
                            "component reference fields require a script://GameAssembly field-map owner",
                        )
                    })?;
                Ok(xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0))
            }
        }
    }

    fn reference_root_type(
        &self,
        owner: ReferenceFieldOwner<'_>,
        field: &str,
        segments: &[FieldPathSeg],
    ) -> Result<FieldType, EditorStateError> {
        let root_name =
            root_field_name(segments).map_err(|message| owner.invalid(field, "", message))?;
        let fields: &[FieldDescriptor] = match owner {
            ReferenceFieldOwner::Component(component) => {
                &self
                    .find_component_descriptor(component)
                    .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?
                    .fields
            }
            ReferenceFieldOwner::Script(script) => {
                &self
                    .find_script_behavior(script)
                    .ok_or_else(|| EditorStateError::MissingScriptBehavior(script.to_string()))?
                    .fields
            }
        };
        let root = fields
            .iter()
            .find(|candidate| candidate.name == root_name)
            .ok_or_else(|| {
                owner.invalid(
                    field,
                    "",
                    "reference field root is absent from the descriptor",
                )
            })?;
        Ok(root.ty.clone())
    }

    fn commit_plain_reference_edit(
        &mut self,
        node_id: &str,
        owner: ReferenceFieldOwner<'_>,
        field: &str,
        next_node: super::Node,
    ) -> Result<(), EditorStateError> {
        let index = self
            .nodes
            .iter()
            .position(|node| node.id == node_id)
            .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.viewport_status = format!("Edited {label_name} {}.", owner.name());
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Edit {label_name} {}.{field}", owner.name()),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    fn commit_instance_reference_edit(
        &mut self,
        owner: ReferenceFieldOwner<'_>,
        field: &str,
        next_effective: super::Node,
        meta: &ExpansionMeta,
        segments: &[FieldPathSeg],
        verb: &str,
    ) -> Result<(), EditorStateError> {
        let root_index = self
            .nodes
            .iter()
            .position(|node| node.id == meta.instance_root_id)
            .ok_or(EditorStateError::NoSelectedNode)?;
        let root_field =
            root_field_name(segments).map_err(|message| owner.invalid(field, "", message))?;
        let next_table = owner_table(&next_effective, owner)?;
        let baseline_owners = match owner {
            ReferenceFieldOwner::Component(_) => &meta.source_baseline_components,
            ReferenceFieldOwner::Script(_) => &meta.source_baseline_scripts,
        };
        let baseline_table = baseline_owners
            .get(owner.name())
            .and_then(toml::Value::as_table);
        let mut overrides = self.nodes[root_index].overrides.clone().unwrap_or_default();
        match next_table.get(root_field) {
            Some(value)
                if baseline_table.and_then(|table| table.get(root_field)) != Some(value) =>
            {
                set_override_owner_field(
                    &mut overrides,
                    &meta.source_node_key,
                    owner.section(),
                    owner.name(),
                    root_field,
                    value.clone(),
                )
            }
            _ => remove_override_owner_field(
                &mut overrides,
                &meta.source_node_key,
                owner.section(),
                owner.name(),
                root_field,
            ),
        }
        if next_effective.refs == meta.source_baseline_refs {
            remove_override_refs(&mut overrides, &meta.source_node_key);
        } else {
            let refs = toml::Value::try_from(next_effective.refs.clone()).map_err(|error| {
                owner.invalid(field, "", format!("serialized-reference override: {error}"))
            })?;
            set_override_refs(&mut overrides, &meta.source_node_key, refs);
        }
        prune_overrides(&mut overrides);
        let next_overrides = (!overrides.is_empty()).then_some(overrides);
        if next_overrides == self.nodes[root_index].overrides {
            return Ok(());
        }
        let mut next_root = self.nodes[root_index].clone();
        next_root.overrides = next_overrides;
        next_root.refresh_inspector_fields();
        let label_name = self.nodes[root_index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[root_index] = next_root;
        after.viewport_status = format!("{verb} {label_name} {}.", owner.name());
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("{verb} {label_name} {}.{field}", owner.name()),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub(super) fn sweep_unreachable_references(
        &self,
        node: &mut super::Node,
    ) -> Result<(), String> {
        let mut roots = VecDeque::new();
        for component in node.components.keys() {
            if component == DISABLED_COMPONENT_KEY {
                continue;
            }
            let Some(descriptor) = self.find_component_descriptor(component) else {
                if node.refs.is_empty() {
                    continue;
                }
                return Err(format!(
                    "component {component:?} has no descriptor; reference reachability is unknown"
                ));
            };
            if !descriptor
                .fields
                .iter()
                .any(|field| field.ty.contains_reference())
            {
                continue;
            }
            let roles = self
                .component_reference_roles(node, component)
                .map_err(|error| error.to_string())?;
            for role in roles {
                self.validate_editor_reference_role(
                    ReferenceFieldOwner::Component(component),
                    &role,
                )?;
                enqueue_editor_reference_root(node, &role, &mut roots)?;
            }
        }
        for script in node.scripts.keys() {
            let Some(behavior) = self.find_script_behavior(script) else {
                if node.refs.is_empty() {
                    continue;
                }
                return Err(format!(
                    "script {script:?} has no behavior descriptor; reference reachability is unknown"
                ));
            };
            if !behavior
                .fields
                .iter()
                .any(|field| field.ty.contains_reference())
            {
                continue;
            }
            let roles = self
                .script_reference_roles(node, script)
                .map_err(|error| error.to_string())?;
            for role in roles {
                self.validate_editor_reference_role(ReferenceFieldOwner::Script(script), &role)?;
                enqueue_editor_reference_root(node, &role, &mut roots)?;
            }
        }
        if roots.is_empty() {
            node.refs = SerializedReferenceTable::new();
            return Ok(());
        }
        let schema = self
            .reference_schema
            .as_ref()
            .ok_or_else(|| "field-map reference schema is unavailable".to_string())?;
        let mut reachable = HashSet::new();
        while let Some(rid) = roots.pop_front() {
            if !reachable.insert(rid) {
                continue;
            }
            let entry = node
                .refs
                .get(rid)
                .ok_or_else(|| format!("serialized-reference root targets missing RID {rid}"))?;
            let payload = ReferencePayload::new(entry.fixed().to_vec(), entry.dynamic().clone());
            let roles = schema
                .owner_payload_reference_roles(
                    SerializedTypeOwnerKind::Reference,
                    entry.type_id(),
                    &payload,
                )
                .map_err(|error| error.to_string())?;
            for role in roles {
                let target = role.target().get();
                if target == 0 {
                    continue;
                }
                let target_entry = node.refs.get(target).ok_or_else(|| {
                    format!("serialized-reference RID {rid} targets missing RID {target}")
                })?;
                if !role.contract().accepts(target_entry.type_id()) {
                    return Err(format!(
                        "serialized-reference RID {rid} targets RID {target} with disallowed type ID {}",
                        target_entry.type_id()
                    ));
                }
                roots.push_back(target);
            }
        }
        let retained = node
            .refs
            .entries()
            .filter(|(rid, _)| reachable.contains(rid))
            .map(|(rid, entry)| (rid, entry.clone()))
            .collect::<Vec<_>>();
        let mut swept = SerializedReferenceTable::new();
        for (rid, entry) in retained {
            swept.insert(rid, entry)?;
        }
        node.refs = swept;
        Ok(())
    }

    fn validate_editor_reference_role(
        &self,
        owner: ReferenceFieldOwner<'_>,
        role: &EditorReferenceRole,
    ) -> Result<(), String> {
        let segments = parse_field_path(&role.path).ok_or_else(|| {
            format!(
                "authoritative reference role has malformed path {:?}",
                role.path
            )
        })?;
        let root_type = self
            .reference_root_type(owner, &role.path, &segments)
            .map_err(|error| error.to_string())?;
        let descriptor = match resolve_leaf_type(&root_type, &segments[1..]) {
            Some(FieldType::Reference { contract }) => contract,
            _ => {
                return Err(format!(
                    "authoritative reference role {:?} has no matching descriptor leaf",
                    role.path
                ))
            }
        };
        let mut descriptor_implementers = descriptor
            .implementers
            .iter()
            .map(|implementer| (implementer.type_id, implementer.full_name.as_str()))
            .collect::<Vec<_>>();
        descriptor_implementers.sort_unstable();
        let mut authoritative_implementers = role
            .implementers
            .iter()
            .map(|implementer| (implementer.type_id, implementer.full_name.as_str()))
            .collect::<Vec<_>>();
        authoritative_implementers.sort_unstable();
        if descriptor.declared_type != role.declared_type
            || descriptor_implementers != authoritative_implementers
        {
            return Err(format!(
                "descriptor reference contract {} does not match authoritative field-map contract {}",
                descriptor.declared_type, role.declared_type
            ));
        }
        Ok(())
    }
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

fn owner_table<'a>(
    node: &'a super::Node,
    owner: ReferenceFieldOwner<'_>,
) -> Result<&'a toml::Table, EditorStateError> {
    match owner {
        ReferenceFieldOwner::Component(component) => node
            .components
            .get(component)
            .and_then(toml::Value::as_table)
            .ok_or_else(|| EditorStateError::ComponentNotAttached(component.to_string())),
        ReferenceFieldOwner::Script(script) => node
            .scripts
            .get(script)
            .and_then(toml::Value::as_table)
            .ok_or_else(|| EditorStateError::UnknownScript {
                script: script.to_string(),
            }),
    }
}

fn owner_table_mut<'a>(
    node: &'a mut super::Node,
    owner: ReferenceFieldOwner<'_>,
) -> Result<&'a mut toml::Table, EditorStateError> {
    match owner {
        ReferenceFieldOwner::Component(component) => node
            .components
            .get_mut(component)
            .and_then(toml::Value::as_table_mut)
            .ok_or_else(|| EditorStateError::ComponentNotAttached(component.to_string())),
        ReferenceFieldOwner::Script(script) => node
            .scripts
            .get_mut(script)
            .and_then(toml::Value::as_table_mut)
            .ok_or_else(|| EditorStateError::UnknownScript {
                script: script.to_string(),
            }),
    }
}

fn apply_replaced_role_to_table(
    layout: &FieldBlobEntry,
    slot: &ReferenceEdgeSlot,
    payload: &ReferencePayload,
    table: &mut toml::Table,
    segments: &[FieldPathSeg],
    root_type: &FieldType,
) -> Result<(), String> {
    ensure_root_value(table, root_type, segments)?;
    match slot {
        ReferenceEdgeSlot::Fixed { field, .. } => {
            let decoded = blob_to_toml(payload.fixed(), &layout.fields);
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
            let value = dynamic_binary_to_toml(bytes, field_layout)
                .ok_or_else(|| format!("dynamic reference field {field:?} could not be decoded"))?;
            set_table_path_value(table, field, expand_flattened_aggregate_paths(value)?)
        }
    }
}

fn expand_flattened_aggregate_paths(value: toml::Value) -> Result<toml::Value, String> {
    match value {
        toml::Value::Array(values) => values
            .into_iter()
            .map(expand_flattened_aggregate_paths)
            .collect::<Result<Vec<_>, _>>()
            .map(toml::Value::Array),
        toml::Value::Table(table) => {
            let mut expanded = toml::Table::new();
            for (path, value) in table {
                let value = expand_flattened_aggregate_paths(value)?;
                let segments = path.split('.').collect::<Vec<_>>();
                insert_expanded_aggregate_value(&mut expanded, &segments, value)?;
            }
            Ok(toml::Value::Table(expanded))
        }
        value => Ok(value),
    }
}

fn insert_expanded_aggregate_value(
    table: &mut toml::Table,
    segments: &[&str],
    value: toml::Value,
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
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    let child = entry
        .as_table_mut()
        .ok_or_else(|| format!("aggregate field path {head:?} conflicts with a scalar leaf"))?;
    insert_expanded_aggregate_value(child, tail, value)
}

fn ensure_root_value(
    table: &mut toml::Table,
    root_type: &FieldType,
    segments: &[FieldPathSeg],
) -> Result<(), String> {
    let root = root_field_name(segments)?;
    if !table.contains_key(root) {
        table.insert(root.to_string(), default_toml_for_type(root_type));
    }
    Ok(())
}

fn set_table_path_value(
    table: &mut toml::Table,
    path: &str,
    value: toml::Value,
) -> Result<(), String> {
    let segments =
        parse_field_path(path).ok_or_else(|| format!("malformed field path {path:?}"))?;
    if segments.len() == 1 {
        table.insert(path.to_string(), value);
        return Ok(());
    }
    set_field_path_value(table, &segments, value)
}

fn table_value<'a>(table: &'a toml::Table, path: &str) -> Option<&'a toml::Value> {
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
    if descriptor.declared_type != metadata.declared_type()
        || descriptor_implementers != metadata_implementers
    {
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
                ))
            }
        };
        validate_descriptor_contract(descriptor, role.contract(), schema)?;
        let target = role.target().get();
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

fn role_path_belongs_to_root(path: &str, root: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|tail| tail.starts_with('.') || tail.starts_with('['))
}

fn lowest_unused_rid(table: &SerializedReferenceTable) -> Result<u64, String> {
    let mut candidate = 1_u64;
    for (rid, _) in table.entries() {
        if rid < candidate {
            continue;
        }
        if rid > candidate {
            break;
        }
        candidate = candidate
            .checked_add(1)
            .ok_or_else(|| "serialized-reference RID space is exhausted".to_string())?;
    }
    if candidate > MAX_SERIALIZED_REFERENCE_ID {
        return Err("serialized-reference RID space is exhausted".to_string());
    }
    Ok(candidate)
}
