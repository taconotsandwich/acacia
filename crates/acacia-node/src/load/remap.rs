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
fn remap_node_ref_fields(
    world: &World,
    node: Uuid,
    script_name: &str,
    value: &mut acacia_binary::Value,
    authoring_to_new: &HashMap<Uuid, Uuid>,
) -> Result<(), NodeError> {
    use acacia_scripting_core::ScriptReferenceFieldRegistry;

    let table = value
        .as_table_mut()
        .expect("script reference remapping requires a field table");
    let registry = world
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
