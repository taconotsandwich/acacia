use super::writer::*;
use crate::load::remap::bfs_index_order;

/// Sort nodes in BFS order: roots first, then their children, etc.
/// Siblings are ordered by the `order` field.
pub(super) fn topological_sort_nodes(mut nodes: Vec<NodeData>) -> Vec<NodeData> {
    let order = bfs_index_order(&nodes);

    // Reorder nodes by the BFS ordering. Handle any nodes not reached by BFS
    // (shouldn't happen, but be safe).
    let mut result = Vec::with_capacity(nodes.len());

    // We need to extract nodes by index without borrowing issues.
    // Replace nodes with dummies and collect in order.
    let mut indexed: Vec<Option<NodeData>> = nodes.drain(..).map(Some).collect();
    for &i in &order {
        if let Some(node) = indexed[i].take() {
            result.push(node);
        }
    }
    // Append any unvisited nodes (safety net).
    for node in indexed.into_iter().flatten() {
        result.push(node);
    }

    result
}

pub(super) fn count_roots(world: &World, entities: &[(Entity, Uuid)], entity_set: &HashSet<Entity>) -> usize {
    entities
        .iter()
        .filter(|&&(entity, _)| {
            world
                .get_component::<Parent>(entity)
                .is_none_or(|parent| !entity_set.contains(&parent.0))
        })
        .count()
}

/// The entity carries no authoritative `NodeDimension` marker, so its kind is
/// unknown and it cannot be serialized.
pub(super) fn missing_dimension_marker_error(uuid: Uuid, name: &str) -> NodeError {
    NodeError::MarkerComponentMismatch {
        node: uuid,
        name: name.to_string(),
        detail: "has no NodeDimension marker (every node must be marked General, 2D, or 3D)".to_string(),
    }
}

/// The entity's authoritative `NodeDimension` marker disagrees with its
/// transform component set; `detail` names the specific contradiction.
pub(super) fn marker_component_mismatch(uuid: Uuid, name: &str, detail: &str) -> NodeError {
    NodeError::MarkerComponentMismatch {
        node: uuid,
        name: name.to_string(),
        detail: detail.to_string(),
    }
}

/// Derive sibling order from position in parent's Children list.
pub(super) fn derive_sibling_order(world: &World, entity: Entity) -> i32 {
    let parent = match world.get_component::<Parent>(entity) {
        Some(p) => p.0,
        None => return 0,
    };

    let children = match world.get_component::<Children>(parent) {
        Some(c) => c,
        None => return 0,
    };

    children
        .0
        .iter()
        .position(|&e| e == entity)
        .map(|i| (i as i32) * 10)
        .unwrap_or(0)
}

/// Serialize a `NodeFile` to a TOML string.
pub fn to_toml_string(tree: &NodeFile) -> Result<String, NodeError> {
    crate::load::format::validate_node_file(tree)?;
    Ok(toml::to_string_pretty(tree)?)
}

/// Write a node file atomically (temp file + rename).
pub fn write_node_file(path: &Path, tree: &NodeFile) -> Result<(), NodeError> {
    let content = to_toml_string(tree)?;
    acacia_paths::durable_fs::atomic_write(path, content.as_bytes())?;
    Ok(())
}
