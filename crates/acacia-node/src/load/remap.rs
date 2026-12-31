#[cfg(feature = "scripting")]
use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec::Vec;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use std::fs;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use std::path::Path;

use acacia_api_desc::{ComponentDescriptor, DescriptorId, FieldDescriptor, FieldId, FieldType};
use acacia_core::__private::collections::{HashMap, HashSet};
#[cfg(feature = "scripting")]
use acacia_ecs::World;
use uuid::Uuid;

#[cfg(any(feature = "scripting", feature = "authoring", all(test, feature = "std")))]
use crate::error::NodeError;
use crate::file::{COMPONENT_FIELDS_FIELD, NodeData};
use crate::registry::NodeComponentRegistry;

/// Rewrite node/component-ref UUIDs in a single script's field table so refs
/// that target nodes within this instantiated asset resolve to the freshly
/// spawned nodes.
///
/// Node and component refs serialize as a node's authoring NodeId (a UUID
/// string in the selected script host's reference metadata). After
/// instantiation every node has a *new* NodeId, so a stored authoring UUID
/// would resolve to nothing. A ref may sit in a fixed field (a single UUID
/// string) or inside a dynamic collection — an `array`/`list` of node refs is a
/// TOML array of UUID strings. For every stored authoring UUID we look it up in
/// `authoring_to_new` and, when it names a node from this same asset, swap in the
/// new UUID. Refs to nodes outside this asset (absent from the map) and asset
/// refs (whose AssetId is stable) are left untouched.
#[cfg(feature = "scripting")]
pub(super) fn remap_node_ref_fields(
    world: &World,
    node: Uuid,
    script_name: &str,
    value: &mut acacia_binary::Value,
    authoring_to_new: &HashMap<Uuid, Uuid>,
) -> Result<(), NodeError> {
    use acacia_script_fields::ScriptReferenceFieldRegistry;

    let table = value
        .as_table_mut()
        .expect("script reference remapping requires a field table");
    let registry =
        world
            .get_resource::<ScriptReferenceFieldRegistry>()
            .ok_or_else(|| NodeError::UnclaimedScriptFields {
                node,
                script: script_name.to_owned(),
            })?;
    registry
        .remap_node_references(script_name, table, |stored| {
            remap_authoring_uuid(stored, authoring_to_new)
        })
        .map_err(|_| NodeError::UnclaimedScriptFields {
            node,
            script: script_name.to_owned(),
        })
}

/// Rewrite a single stored authoring-UUID string to the freshly-spawned NodeId
/// when it names a node from this asset, or `None` when the string is not a UUID
/// or the UUID targets a node outside the instantiated set.
pub(super) fn remap_authoring_uuid(stored: &str, authoring_to_new: &HashMap<Uuid, Uuid>) -> Option<String> {
    let authoring_id = Uuid::parse_str(stored).ok()?;
    authoring_to_new.get(&authoring_id).map(|new_id| new_id.to_string())
}

/// Rewrite the node references in one component's decoded `fields` as
/// [`remap_node_refs`] does.
pub(super) fn remap_component_node_refs(
    descriptor: &ComponentDescriptor,
    fields: &mut acacia_binary::Table,
    remap: impl Fn(&str) -> Option<String>,
) {
    for_each_node_ref_field(
        descriptor,
        fields,
        |field| field.name.clone(),
        |_, stored| remap_node_refs(stored, &remap),
    );
}

/// Visit the value of each field of a stored component that holds node
/// references, with the field's type: a node reference or a list of them as
/// it is, and each row of a list of tables field by field. The component may
/// have either stored form: fields by name under its name or descriptor key,
/// or fields by id under its descriptor id. Nothing is visited in one
/// `registry` does not know.
pub(crate) fn for_each_stored_node_ref(
    registry: &NodeComponentRegistry,
    component: &str,
    stored: &mut acacia_binary::Value,
    visit: impl FnMut(&FieldType, &mut acacia_binary::Value),
) {
    let Some(registration) = registry.get_by_stored_key(component) else {
        return;
    };
    let descriptor = &registration.component_descriptor;
    let Some(table) = stored.as_table_mut() else {
        return;
    };
    if component.parse::<DescriptorId>().is_err() {
        for_each_node_ref_field(descriptor, table, |field| field.name.clone(), visit);
    } else if let Some(acacia_binary::Value::Table(fields)) = table.get_mut(COMPONENT_FIELDS_FIELD) {
        let field_id = |field: &FieldDescriptor| FieldId::from_component_field(&descriptor.key, &field.name);
        for_each_node_ref_field(descriptor, fields, |field| field_id(field).to_string(), visit);
    }
}

/// Visit the value in `fields` of each field that holds node references, each
/// stored under the key `field_key` gives it, as [`for_each_stored_node_ref`]
/// does.
fn for_each_node_ref_field(
    descriptor: &ComponentDescriptor,
    fields: &mut acacia_binary::Table,
    field_key: impl Fn(&FieldDescriptor) -> String,
    mut visit: impl FnMut(&FieldType, &mut acacia_binary::Value),
) {
    for field in descriptor.fields.iter().filter(|field| holds_node_refs(&field.ty)) {
        if let Some(stored) = fields.get_mut(&field_key(field)) {
            visit_node_refs(&field.ty, stored, &mut visit);
        }
    }
}

/// Visit `stored`, a value of type `ty` that holds node references, down to
/// each node reference or list of them. Row keys are the row fields' names: a
/// list of tables is stored as authored under its field's key.
fn visit_node_refs(
    ty: &FieldType,
    stored: &mut acacia_binary::Value,
    visit: &mut impl FnMut(&FieldType, &mut acacia_binary::Value),
) {
    match ty {
        FieldType::Array { element } if matches!(**element, FieldType::Table { .. }) => {
            if let acacia_binary::Value::Array(rows) = stored {
                for row in rows {
                    visit_node_refs(element, row, visit);
                }
            }
        }
        FieldType::Table { fields } => {
            if let acacia_binary::Value::Table(row) = stored {
                for field in fields.iter().filter(|field| holds_node_refs(&field.ty)) {
                    if let Some(value) = row.get_mut(&field.name) {
                        visit_node_refs(&field.ty, value, visit);
                    }
                }
            }
        }
        _ => visit(ty, stored),
    }
}

/// Rewrite the value of a field that holds node references: its id string, or
/// every id string of its list. A reference that `remap` has no id for names a
/// node outside the remapped set and stays as authored.
pub(crate) fn remap_node_refs(stored: &mut acacia_binary::Value, remap: impl Fn(&str) -> Option<String>) {
    match stored {
        acacia_binary::Value::String(stored) => remap_stored_id(stored, &remap),
        acacia_binary::Value::Array(items) => {
            for item in items {
                if let acacia_binary::Value::String(stored) = item {
                    remap_stored_id(stored, &remap);
                }
            }
        }
        _ => {}
    }
}

/// Whether a field of type `ty` stores node ids: a node reference, a list of
/// them, or a list of table rows that hold one.
fn holds_node_refs(ty: &FieldType) -> bool {
    match ty {
        FieldType::EntityRef => true,
        FieldType::Array { element } => match &**element {
            FieldType::EntityRef => true,
            FieldType::Table { fields } => fields.iter().any(|field| holds_node_refs(&field.ty)),
            _ => false,
        },
        _ => false,
    }
}

fn remap_stored_id(stored: &mut String, remap: &impl Fn(&str) -> Option<String>) {
    if let Some(new_id) = remap(stored.trim()) {
        *stored = new_id;
    }
}

/// Read a node file from disk.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn read_node_file(path: &Path) -> Result<String, NodeError> {
    let content = fs::read_to_string(path)?;
    Ok(content)
}

/// What of a node its place in the world's order follows from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TreePlace {
    pub(crate) id: Uuid,
    pub(crate) parent: Option<Uuid>,
    pub(crate) order: i32,
}

pub(crate) fn tree_place(node: &NodeData) -> TreePlace {
    TreePlace {
        id: node.id,
        parent: node.parent,
        order: node.order,
    }
}

/// Sort nodes topologically: parents before children, siblings by order.
pub(crate) fn topological_sort(nodes: &[NodeData]) -> Vec<&NodeData> {
    bfs_index_order(nodes, tree_place)
        .into_iter()
        .map(|index| &nodes[index])
        .collect()
}

/// Return the positions of nodes reached by a breadth-first parent/child walk.
pub(crate) fn bfs_index_order<T>(nodes: &[T], place: impl Fn(&T) -> TreePlace) -> Vec<usize> {
    let places: Vec<TreePlace> = nodes.iter().map(place).collect();
    let uuid_set: HashSet<Uuid> = places.iter().map(|place| place.id).collect();

    let mut roots = Vec::new();
    let mut children_map: HashMap<Uuid, Vec<usize>> = HashMap::new();

    for (index, place) in places.iter().enumerate() {
        match place.parent {
            Some(parent_uuid) if uuid_set.contains(&parent_uuid) => {
                children_map.entry(parent_uuid).or_default().push(index);
            }
            _ => {
                roots.push(index);
            }
        }
    }

    // Sort siblings by order.
    roots.sort_by_key(|&index| places[index].order);
    for children in children_map.values_mut() {
        children.sort_by_key(|&index| places[index].order);
    }

    // BFS to produce topological order.
    let mut result = Vec::with_capacity(nodes.len());
    let mut queue = alloc::collections::VecDeque::new();

    for &root in &roots {
        queue.push_back(root);
    }

    while let Some(index) = queue.pop_front() {
        result.push(index);
        if let Some(children) = children_map.get(&places[index].id) {
            for &child in children {
                queue.push_back(child);
            }
        }
    }

    result
}
