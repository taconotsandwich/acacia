pub(super) fn build_parameter_layout(ast: &GraphAst) -> ParameterLayout {
    let mut layout = ParameterLayout::default();
    for param in &ast.parameters {
        match param.param_type {
            AstParameterType::Float => {
                let idx = layout.float_names.len() as u16;
                layout.float_names.insert(param.name.clone(), idx);
            }
            AstParameterType::Bool => {
                let idx = layout.bool_names.len() as u16;
                layout.bool_names.insert(param.name.clone(), idx);
            }
            AstParameterType::Int => {
                let idx = layout.int_names.len() as u16;
                layout.int_names.insert(param.name.clone(), idx);
            }
            AstParameterType::Trigger => {
                let idx = layout.trigger_names.len() as u16;
                layout.trigger_names.insert(param.name.clone(), idx);
            }
            AstParameterType::Vec3 => {
                let idx = layout.vec3_names.len() as u16;
                layout.vec3_names.insert(param.name.clone(), idx);
            }
        }
    }
    layout
}

use super::*;

// ---------------------------------------------------------------------------
// Build adjacency
// ---------------------------------------------------------------------------

pub(super) fn build_adjacency(
    ast: &GraphAst,
) -> (HashMap<NodeId, Vec<NodeId>>, HashMap<NodeId, Vec<NodeId>>) {
    let mut forward: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
    let mut reverse: HashMap<NodeId, Vec<NodeId>> = HashMap::new();

    for node in &ast.nodes {
        forward.entry(node.id).or_default();
        reverse.entry(node.id).or_default();
    }

    for conn in &ast.connections {
        forward
            .entry(conn.from_node)
            .or_default()
            .push(conn.to_node);
        reverse
            .entry(conn.to_node)
            .or_default()
            .push(conn.from_node);
    }

    (forward, reverse)
}

// ---------------------------------------------------------------------------
// Topological sort (Kahn's algorithm)
// ---------------------------------------------------------------------------

pub(super) fn topological_sort(
    ast: &GraphAst,
    forward: &HashMap<NodeId, Vec<NodeId>>,
    reverse: &HashMap<NodeId, Vec<NodeId>>,
) -> Result<Vec<NodeId>, CompileError> {
    let mut in_degree: HashMap<NodeId, usize> = HashMap::new();
    for node in &ast.nodes {
        in_degree.insert(node.id, reverse.get(&node.id).map_or(0, |v| v.len()));
    }

    let mut queue: Vec<NodeId> = in_degree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(&id, _)| id)
        .collect();
    queue.sort(); // deterministic ordering

    let mut sorted = Vec::new();

    while let Some(node_id) = queue.pop() {
        sorted.push(node_id);
        if let Some(neighbors) = forward.get(&node_id) {
            for &next in neighbors {
                if let Some(deg) = in_degree.get_mut(&next) {
                    *deg -= 1;
                    if *deg == 0 {
                        queue.push(next);
                        queue.sort(); // maintain deterministic ordering
                    }
                }
            }
        }
    }

    if sorted.len() != ast.nodes.len() {
        return Err(CompileError::CycleDetected);
    }

    Ok(sorted)
}

// ---------------------------------------------------------------------------
// Assign pose slots
// ---------------------------------------------------------------------------

pub(super) fn assign_pose_slots(
    sorted_ids: &[NodeId],
    ast: &GraphAst,
) -> (HashMap<NodeId, u8>, u8) {
    let node_by_id: HashMap<NodeId, &crate::graph::ast::AstNode> =
        ast.nodes.iter().map(|n| (n.id, n)).collect();

    let mut slot_map = HashMap::new();
    let mut next_slot: u8 = 0;

    for &id in sorted_ids {
        let node = node_by_id[&id];
        // Output node doesn't produce its own slot — it reads from its input.
        if node.node_type == "Output" {
            // Assign a dummy slot (won't be used).
            slot_map.insert(id, 0);
        } else {
            slot_map.insert(id, next_slot);
            next_slot = next_slot.saturating_add(1);
        }
    }

    (slot_map, next_slot)
}

// ---------------------------------------------------------------------------
// Build input map
// ---------------------------------------------------------------------------

/// Maps (to_node, to_port) → from_node.
pub(super) fn build_input_map(ast: &GraphAst) -> HashMap<(NodeId, String), NodeId> {
    let mut map = HashMap::new();
    for conn in &ast.connections {
        map.insert((conn.to_node, conn.to_port.clone()), conn.from_node);
    }
    map
}

// ---------------------------------------------------------------------------
// Resolve input slot
// ---------------------------------------------------------------------------

pub(super) fn resolve_input(
    node_id: NodeId,
    port: &str,
    input_map: &HashMap<(NodeId, String), NodeId>,
    slot_map: &HashMap<NodeId, u8>,
) -> Result<u8, CompileError> {
    let from_node = input_map.get(&(node_id, port.to_string())).ok_or_else(|| {
        CompileError::UnconnectedInput {
            node_id,
            port: port.to_string(),
        }
    })?;
    Ok(slot_map[from_node])
}

pub(super) fn resolve_input_opt(
    node_id: NodeId,
    port: &str,
    input_map: &HashMap<(NodeId, String), NodeId>,
    slot_map: &HashMap<NodeId, u8>,
) -> Option<u8> {
    input_map
        .get(&(node_id, port.to_string()))
        .map(|from| slot_map[from])
}

// ---------------------------------------------------------------------------
// Resolve parameter index
// ---------------------------------------------------------------------------

pub(super) fn resolve_float_param(
    layout: &ParameterLayout,
    name: &str,
) -> Result<u16, CompileError> {
    layout
        .float_index(name)
        .ok_or_else(|| CompileError::UnknownParameter(name.to_string()))
}

pub(super) fn resolve_int_param(layout: &ParameterLayout, name: &str) -> Result<u16, CompileError> {
    layout
        .int_index(name)
        .ok_or_else(|| CompileError::UnknownParameter(name.to_string()))
}

pub(super) fn resolve_vec3_param(
    layout: &ParameterLayout,
    name: &str,
) -> Result<u16, CompileError> {
    layout
        .vec3_index(name)
        .ok_or_else(|| CompileError::UnknownParameter(name.to_string()))
}

// ---------------------------------------------------------------------------
// Helpers for reading AST properties
// ---------------------------------------------------------------------------

pub(super) fn get_prop<'a>(
    node: &'a crate::graph::ast::AstNode,
    key: &str,
) -> Result<&'a str, CompileError> {
    node.properties
        .get(key)
        .map(|s| s.as_str())
        .ok_or_else(|| CompileError::MissingProperty {
            node_id: node.id,
            node_type: node.node_type.clone(),
            property: key.to_string(),
        })
}

pub(super) fn get_prop_f32(
    node: &crate::graph::ast::AstNode,
    key: &str,
) -> Result<f32, CompileError> {
    get_prop(node, key)?
        .parse()
        .map_err(|_| CompileError::MissingProperty {
            node_id: node.id,
            node_type: node.node_type.clone(),
            property: key.to_string(),
        })
}

pub(super) fn get_prop_u16(
    node: &crate::graph::ast::AstNode,
    key: &str,
) -> Result<u16, CompileError> {
    get_prop(node, key)?
        .parse()
        .map_err(|_| CompileError::MissingProperty {
            node_id: node.id,
            node_type: node.node_type.clone(),
            property: key.to_string(),
        })
}

pub(super) fn get_prop_opt<'a>(node: &'a crate::graph::ast::AstNode, key: &str) -> Option<&'a str> {
    node.properties.get(key).map(|s| s.as_str())
}

pub(super) fn invalid_prop(
    node: &crate::graph::ast::AstNode,
    property: &str,
    reason: impl Into<String>,
) -> CompileError {
    CompileError::InvalidProperty {
        node_id: node.id,
        node_type: node.node_type.clone(),
        property: property.to_string(),
        reason: reason.into(),
    }
}

pub(super) fn parse_u16_list(
    node: &crate::graph::ast::AstNode,
    property: &str,
) -> Result<Vec<u16>, CompileError> {
    let Some(raw) = get_prop_opt(node, property) else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    raw.split(',')
        .map(|part| {
            part.trim()
                .parse::<u16>()
                .map_err(|_| invalid_prop(node, property, format!("invalid u16 '{part}'")))
        })
        .collect()
}

pub(super) fn parse_f32_list(
    node: &crate::graph::ast::AstNode,
    property: &str,
) -> Result<Vec<f32>, CompileError> {
    let Some(raw) = get_prop_opt(node, property) else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    raw.split(',')
        .map(|part| {
            part.trim()
                .parse::<f32>()
                .map_err(|_| invalid_prop(node, property, format!("invalid f32 '{part}'")))
        })
        .collect()
}

pub(super) fn parse_chain3(
    node: &crate::graph::ast::AstNode,
    property: &str,
) -> Result<[u16; 3], CompileError> {
    let values = parse_u16_list(node, property)?;
    if values.len() != 3 {
        return Err(invalid_prop(
            node,
            property,
            "expected exactly three comma-separated bone indices",
        ));
    }
    Ok([values[0], values[1], values[2]])
}

pub(super) fn parse_bone_mask(
    node: &crate::graph::ast::AstNode,
    property: &str,
) -> Result<Option<BoneMask>, CompileError> {
    let weights = parse_f32_list(node, property)?;
    if weights.is_empty() {
        Ok(None)
    } else {
        Ok(Some(BoneMask { weights }))
    }
}

pub(super) fn parse_asset_id(
    node: &crate::graph::ast::AstNode,
    property: &str,
    value: &str,
) -> Result<AssetId, CompileError> {
    value
        .trim()
        .parse::<AssetId>()
        .map_err(|err| invalid_prop(node, property, err.to_string()))
}
