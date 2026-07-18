use super::writer::*;

/// Sort nodes in BFS order: roots first, then their children, etc.
/// Siblings are ordered by the `order` field.
pub(super) fn topological_sort_nodes(mut nodes: Vec<NodeData>) -> Vec<NodeData> {
    let uuid_set: std::collections::HashSet<Uuid> = nodes.iter().map(|n| n.id).collect();
    let mut children_map: HashMap<Uuid, Vec<usize>> = HashMap::new();
    let mut root_indices: Vec<usize> = Vec::new();

    for (i, node) in nodes.iter().enumerate() {
        match node.parent {
            Some(parent_uuid) if uuid_set.contains(&parent_uuid) => {
                children_map.entry(parent_uuid).or_default().push(i);
            }
            _ => {
                root_indices.push(i);
            }
        }
    }

    // Sort roots and children groups by order field.
    root_indices.sort_by_key(|&i| nodes[i].order);
    for children in children_map.values_mut() {
        children.sort_by_key(|&i| nodes[i].order);
    }

    // BFS traversal.
    let mut order: Vec<usize> = Vec::with_capacity(nodes.len());
    let mut queue = std::collections::VecDeque::new();
    for &i in &root_indices {
        queue.push_back(i);
    }
    while let Some(i) = queue.pop_front() {
        order.push(i);
        if let Some(children) = children_map.get(&nodes[i].id) {
            for &ci in children {
                queue.push_back(ci);
            }
        }
    }

    // Reorder nodes by the BFS ordering. Handle any nodes not reached by BFS
    // (shouldn't happen, but be safe).
    let mut visited = vec![false; nodes.len()];
    let mut result = Vec::with_capacity(nodes.len());
    for &i in &order {
        visited[i] = true;
    }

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

pub(super) fn count_roots(
    world: &World,
    entities: &[Entity],
    entity_set: &HashSet<Entity>,
) -> usize {
    entities
        .iter()
        .filter(|&&entity| {
            world
                .get_component::<Parent>(entity)
                .is_none_or(|parent| !entity_set.contains(&parent.0))
        })
        .count()
}

pub(super) fn missing_entity_uuid_error(entity: Entity) -> NodeError {
    NodeError::ComponentDeserialize {
        component: "EntityId".to_string(),
        message: format!("entity {entity:?} must have a UUID assigned before saving"),
    }
}

/// The entity carries no authoritative `NodeDimension` marker, so its kind is
/// unknown and it cannot be serialized.
pub(super) fn missing_dimension_marker_error(uuid: Uuid, name: &str) -> NodeError {
    NodeError::MarkerComponentMismatch {
        node: uuid,
        name: name.to_string(),
        detail: "has no NodeDimension marker (every node must be marked General, 2D, or 3D)"
            .to_string(),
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

pub(super) fn missing_parent_uuid_error(entity: Entity, parent: Entity) -> NodeError {
    NodeError::ComponentDeserialize {
        component: "Parent".to_string(),
        message: format!(
            "entity {entity:?} has included parent {parent:?} without a UUID assigned"
        ),
    }
}

/// Derive sibling order from position in parent's Children list.
pub(super) fn derive_sibling_order(world: &World, entity: Entity) -> i32 {
    let parent = match world.get_component::<Parent>(entity) {
        Some(p) => p.0,
        None => return 0,
    };

    let children = match world.get_component::<Children>(parent) {
        Some(c) => &c.0,
        None => return 0,
    };

    children
        .iter()
        .position(|&e| e == entity)
        .map(|i| (i as i32) * 10)
        .unwrap_or(0)
}

/// Serialize a `NodeFile` to a TOML string.
///
/// Float values are cleaned up to avoid f32 precision noise in the output
/// (e.g. `0.3` instead of `0.30000001192092896`).
pub fn to_toml_string(tree: &NodeFile) -> Result<String, NodeError> {
    crate::load::validate_node_file_v1(tree)?;
    let s = toml::to_string_pretty(tree)?;
    Ok(clean_f32_floats_in_toml(&s))
}

/// Replace f64 float literals in a TOML string that look like imprecise f32
/// representations with their clean minimal form.  Operates on the serialized
/// text so the original section ordering is preserved.
pub(super) fn clean_f32_floats_in_toml(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut in_string = false;
    let mut string_delimiter = 0u8;
    let mut triple_string = false;
    let mut escaped = false;

    while i < bytes.len() {
        if in_string {
            result.push(bytes[i] as char);

            if string_delimiter == b'"' && !triple_string {
                if escaped {
                    escaped = false;
                } else if bytes[i] == b'\\' {
                    escaped = true;
                } else if bytes[i] == b'"' {
                    in_string = false;
                }
                i += 1;
                continue;
            }

            if triple_string {
                if i + 2 < bytes.len()
                    && bytes[i] == string_delimiter
                    && bytes[i + 1] == string_delimiter
                    && bytes[i + 2] == string_delimiter
                {
                    result.push(bytes[i + 1] as char);
                    result.push(bytes[i + 2] as char);
                    i += 3;
                    in_string = false;
                    triple_string = false;
                    continue;
                }
            } else if bytes[i] == string_delimiter {
                in_string = false;
            }

            i += 1;
            continue;
        }

        if bytes[i] == b'"' || bytes[i] == b'\'' {
            in_string = true;
            string_delimiter = bytes[i];
            triple_string =
                i + 2 < bytes.len() && bytes[i + 1] == bytes[i] && bytes[i + 2] == bytes[i];
            if triple_string {
                result.push(bytes[i] as char);
                result.push(bytes[i + 1] as char);
                result.push(bytes[i + 2] as char);
                i += 3;
            } else {
                result.push(bytes[i] as char);
                i += 1;
            }
            escaped = false;
            continue;
        }

        // Look for the start of a float literal: optional minus, then digit.
        let start = i;
        let mut j = i;

        // Optional leading minus.
        if j < bytes.len() && bytes[j] == b'-' {
            j += 1;
        }

        // Need at least one digit, a dot, and digits after the dot.
        let digit_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j == digit_start || j >= bytes.len() || bytes[j] != b'.' {
            result.push(bytes[i] as char);
            i += 1;
            continue;
        }
        j += 1; // skip dot
        let frac_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        let frac_digits = j - frac_start;

        // Only clean floats with 8+ fractional digits (f32->f64 noise signal).
        if frac_digits < 8 {
            result.push(bytes[i] as char);
            i += 1;
            continue;
        }

        // Make sure the preceding char isn't a letter/underscore (not a float).
        if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
            result.push(bytes[i] as char);
            i += 1;
            continue;
        }

        let token = &input[start..j];
        if let Ok(f) = token.parse::<f64>() {
            let as_f32 = f as f32;
            if (as_f32 as f64 - f).abs() <= f64::EPSILON * f.abs().max(1.0) {
                result.push_str(&format!("{as_f32}"));
                i = j;
                continue;
            }
        }
        result.push(bytes[i] as char);
        i += 1;
    }

    result
}

/// Write a node file atomically (temp file + rename).
pub fn write_node_file(path: &Path, tree: &NodeFile) -> Result<(), NodeError> {
    let content = to_toml_string(tree)?;
    let temp_path = path.with_extension("acacia.tmp");
    fs::write(&temp_path, &content)?;
    fs::rename(&temp_path, path)?;
    Ok(())
}
