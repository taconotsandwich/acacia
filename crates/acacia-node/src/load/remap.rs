/// Rewrite node/component-ref UUIDs in a single script's field table so refs
/// that target nodes within this instantiated asset resolve to the freshly
/// spawned nodes.
///
/// Node and component refs serialize as a node's authoring NodeId (a UUID
/// string, tagged [`FIELD_TAG_NODE_REF`] in the field map). After
/// instantiation every node has a *new* NodeId, so a stored authoring UUID
/// would resolve to nothing. A ref may sit in a fixed field (a single UUID
/// string) or inside a dynamic collection — an `array`/`list` of node refs is a
/// TOML array of UUID strings. For every stored authoring UUID we look it up in
/// `authoring_to_new` and, when it names a node from this same asset, swap in the
/// new UUID. Refs to nodes outside this asset (absent from the map) and asset
/// refs ([`FIELD_TAG_ASSET_REF`], whose AssetId is stable) are left untouched. A
/// no-op when no field map is loaded or the script type is unknown.
#[cfg(feature = "scripting")]
fn remap_node_ref_fields(
    world: &World,
    script_name: &str,
    value: &mut acacia_binary::Value,
    authoring_to_new: &HashMap<Uuid, Uuid>,
) {
    use acacia_scripting_core::field_map::{
        remap_dynamic_node_refs, FieldMapResource, FIELD_TAG_NODE_REF,
    };

    let Some(table) = value.as_table_mut() else {
        return;
    };

    let Some(field_map) = world.get_resource::<FieldMapResource>() else {
        return;
    };
    let Some(entry) = field_map.get_by_name(script_name) else {
        return;
    };

    // Fixed node/component-ref fields: a single UUID string.
    for field in &entry.fields {
        if field.type_tag != FIELD_TAG_NODE_REF {
            continue;
        }
        if let Some(value) = script_field_value_mut(table, &field.name) {
            remap_toml_node_ref(value, authoring_to_new);
        }
    }

    // Dynamic collections may carry direct node refs or refs inside flattened
    // aggregate roles. The field-map helper owns each collection's authored TOML
    // shape and leaves stable asset ids untouched.
    for field in &entry.dynamic_fields {
        let Some(value) = script_field_value_mut(table, &field.name) else {
            continue;
        };
        remap_dynamic_node_refs(value, field, |stored| {
            remap_authoring_uuid(stored, authoring_to_new)
        });
    }
}

#[cfg(feature = "scripting")]
fn script_field_value_mut<'a>(
    table: &'a mut acacia_binary::Table,
    path: &str,
) -> Option<&'a mut acacia_binary::Value> {
    if table.contains_key(path) {
        return table.get_mut(path);
    }
    let (head, tail) = path.split_once('.')?;
    script_field_value_mut(table.get_mut(head)?.as_table_mut()?, tail)
}

#[cfg(feature = "scripting")]
fn remap_toml_node_ref(value: &mut acacia_binary::Value, authoring_to_new: &HashMap<Uuid, Uuid>) {
    let acacia_binary::Value::String(stored) = value else {
        return;
    };
    if let Some(remapped) = remap_authoring_uuid(stored, authoring_to_new) {
        *stored = remapped;
    }
}

/// Rewrite a single stored authoring-UUID string to the freshly-spawned NodeId
/// when it names a node from this asset, or `None` when the string is not a UUID
/// or the UUID targets a node outside the instantiated set.
#[cfg(feature = "scripting")]
fn remap_authoring_uuid(stored: &str, authoring_to_new: &HashMap<Uuid, Uuid>) -> Option<String> {
    let authoring_id = Uuid::parse_str(stored).ok()?;
    authoring_to_new
        .get(&authoring_id)
        .map(|new_id| new_id.to_string())
}

/// Read a node file from disk.
#[cfg(any(feature = "authoring", test))]
pub fn read_node_file(path: &Path) -> Result<String, NodeError> {
    let content = fs::read_to_string(path)?;
    Ok(content)
}

/// Sort nodes topologically: parents before children, siblings by order.
pub(crate) fn topological_sort(nodes: &[NodeData]) -> Vec<&NodeData> {
    let uuid_set: HashMap<Uuid, &NodeData> = nodes.iter().map(|n| (n.id, n)).collect();

    let mut roots: Vec<&NodeData> = Vec::new();
    let mut children_map: HashMap<Uuid, Vec<&NodeData>> = HashMap::new();

    for node in nodes {
        match node.parent {
            Some(parent_uuid) if uuid_set.contains_key(&parent_uuid) => {
                children_map.entry(parent_uuid).or_default().push(node);
            }
            _ => {
                roots.push(node);
            }
        }
    }

    // Sort siblings by order.
    roots.sort_by_key(|n| n.order);
    for children in children_map.values_mut() {
        children.sort_by_key(|n| n.order);
    }

    // BFS to produce topological order.
    let mut result = Vec::with_capacity(nodes.len());
    let mut queue = std::collections::VecDeque::new();

    for root in &roots {
        queue.push_back(*root);
    }

    while let Some(node) = queue.pop_front() {
        result.push(node);
        if let Some(children) = children_map.get(&node.id) {
            for child in children {
                queue.push_back(child);
            }
        }
    }

    result
}
