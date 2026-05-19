//! Graph compiler: AST → flat Vec<GraphNode>.

use std::collections::HashMap;

use thiserror::Error;

use acacia_core::AssetId;

use crate::graph::ast::{AstParameterType, GraphAst, NodeId};
use crate::graph::node::*;
use crate::graph::parameter::ParameterLayout;
use crate::pose::BoneMask;

#[derive(Debug, Error)]
pub enum CompileError {
    #[error("empty graph: no nodes")]
    EmptyGraph,
    #[error("no output node found")]
    NoOutput,
    #[error("multiple output nodes found")]
    MultipleOutputs,
    #[error("cycle detected in graph")]
    CycleDetected,
    #[error("type mismatch: {0}")]
    TypeMismatch(String),
    #[error("unknown node type: {0}")]
    UnknownNodeType(String),
    #[error("missing property '{property}' on node {node_id} (type: {node_type})")]
    MissingProperty {
        node_id: NodeId,
        node_type: String,
        property: String,
    },
    #[error("invalid property '{property}' on node {node_id} (type: {node_type}): {reason}")]
    InvalidProperty {
        node_id: NodeId,
        node_type: String,
        property: String,
        reason: String,
    },
    #[error("unknown parameter '{0}'")]
    UnknownParameter(String),
    #[error("unconnected input port '{port}' on node {node_id}")]
    UnconnectedInput { node_id: NodeId, port: String },
}

/// Compile a graph AST into a flat evaluated graph.
///
/// Steps: validate → topological sort → allocate state → allocate pose slots → emit nodes.
pub fn compile(ast: &GraphAst) -> Result<CompiledAnimationGraph, CompileError> {
    if ast.nodes.is_empty() {
        return Err(CompileError::EmptyGraph);
    }

    // Verify exactly one Output node exists.
    let output_count = ast.nodes.iter().filter(|n| n.node_type == "Output").count();
    if output_count == 0 {
        return Err(CompileError::NoOutput);
    }
    if output_count > 1 {
        return Err(CompileError::MultipleOutputs);
    }

    // Build parameter layout from AST parameters.
    let layout = build_parameter_layout(ast);

    // Build adjacency lists (forward: from→[to], reverse: to→[from]).
    let (forward, reverse) = build_adjacency(ast);

    // Topological sort (Kahn's algorithm).
    let sorted_ids = topological_sort(ast, &forward, &reverse)?;

    // Assign a pose slot index to each node (its output slot).
    let (slot_map, max_slots) = assign_pose_slots(&sorted_ids, ast);

    // Build a map of connections: (to_node, to_port) → (from_node, from_port).
    let input_map = build_input_map(ast);

    // Assign state blob offsets for stateful nodes and emit GraphNode variants.
    let mut state_offset: u32 = 0;
    let mut nodes = Vec::new();
    let mut clip_refs = Vec::new();
    let mut metadata = Vec::new();

    let node_by_id: HashMap<NodeId, &crate::graph::ast::AstNode> =
        ast.nodes.iter().map(|n| (n.id, n)).collect();

    for &node_id in &sorted_ids {
        let ast_node = node_by_id[&node_id];
        let out_slot = slot_map[&node_id];

        let graph_node = emit_node(
            ast_node,
            out_slot,
            &slot_map,
            &input_map,
            &layout,
            &mut state_offset,
            &mut clip_refs,
        )?;

        metadata.push(StateDebugInfo {
            node_name: ast_node
                .properties
                .get("name")
                .cloned()
                .unwrap_or_else(|| format!("{}_{}", ast_node.node_type, ast_node.id)),
            editor_position: ast_node.position,
            node_type: ast_node.node_type.clone(),
        });

        nodes.push(graph_node);
    }

    Ok(CompiledAnimationGraph {
        nodes,
        parameter_layout: layout,
        clip_references: clip_refs,
        max_concurrent_poses: max_slots,
        state_size: state_offset,
        state_metadata: metadata,
    })
}

// ---------------------------------------------------------------------------
// Build ParameterLayout
// ---------------------------------------------------------------------------

fn build_parameter_layout(ast: &GraphAst) -> ParameterLayout {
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

// ---------------------------------------------------------------------------
// Build adjacency
// ---------------------------------------------------------------------------

fn build_adjacency(ast: &GraphAst) -> (HashMap<NodeId, Vec<NodeId>>, HashMap<NodeId, Vec<NodeId>>) {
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

fn topological_sort(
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

fn assign_pose_slots(sorted_ids: &[NodeId], ast: &GraphAst) -> (HashMap<NodeId, u8>, u8) {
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
fn build_input_map(ast: &GraphAst) -> HashMap<(NodeId, String), NodeId> {
    let mut map = HashMap::new();
    for conn in &ast.connections {
        map.insert((conn.to_node, conn.to_port.clone()), conn.from_node);
    }
    map
}

// ---------------------------------------------------------------------------
// Resolve input slot
// ---------------------------------------------------------------------------

fn resolve_input(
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

fn resolve_input_opt(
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

fn resolve_float_param(layout: &ParameterLayout, name: &str) -> Result<u16, CompileError> {
    layout
        .float_index(name)
        .ok_or_else(|| CompileError::UnknownParameter(name.to_string()))
}

fn resolve_int_param(layout: &ParameterLayout, name: &str) -> Result<u16, CompileError> {
    layout
        .int_index(name)
        .ok_or_else(|| CompileError::UnknownParameter(name.to_string()))
}

fn resolve_vec3_param(layout: &ParameterLayout, name: &str) -> Result<u16, CompileError> {
    layout
        .vec3_index(name)
        .ok_or_else(|| CompileError::UnknownParameter(name.to_string()))
}

// ---------------------------------------------------------------------------
// Helpers for reading AST properties
// ---------------------------------------------------------------------------

fn get_prop<'a>(node: &'a crate::graph::ast::AstNode, key: &str) -> Result<&'a str, CompileError> {
    node.properties
        .get(key)
        .map(|s| s.as_str())
        .ok_or_else(|| CompileError::MissingProperty {
            node_id: node.id,
            node_type: node.node_type.clone(),
            property: key.to_string(),
        })
}

fn get_prop_f32(node: &crate::graph::ast::AstNode, key: &str) -> Result<f32, CompileError> {
    get_prop(node, key)?
        .parse()
        .map_err(|_| CompileError::MissingProperty {
            node_id: node.id,
            node_type: node.node_type.clone(),
            property: key.to_string(),
        })
}

fn get_prop_u16(node: &crate::graph::ast::AstNode, key: &str) -> Result<u16, CompileError> {
    get_prop(node, key)?
        .parse()
        .map_err(|_| CompileError::MissingProperty {
            node_id: node.id,
            node_type: node.node_type.clone(),
            property: key.to_string(),
        })
}

fn get_prop_opt<'a>(node: &'a crate::graph::ast::AstNode, key: &str) -> Option<&'a str> {
    node.properties.get(key).map(|s| s.as_str())
}

fn invalid_prop(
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

fn parse_u16_list(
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

fn parse_f32_list(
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

fn parse_chain3(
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

fn parse_bone_mask(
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

fn parse_asset_id(
    node: &crate::graph::ast::AstNode,
    property: &str,
    value: &str,
) -> Result<AssetId, CompileError> {
    value
        .trim()
        .parse::<AssetId>()
        .map_err(|err| invalid_prop(node, property, err.to_string()))
}

fn parse_blend_entries_1d(
    node: &crate::graph::ast::AstNode,
    property: &str,
    state_offset: &mut u32,
    clip_refs: &mut Vec<AssetId>,
) -> Result<Vec<BlendEntry1D>, CompileError> {
    let Some(raw) = get_prop_opt(node, property) else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    raw.split(';')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let (position, clip_id) = entry
                .split_once(':')
                .ok_or_else(|| invalid_prop(node, property, "entry must be position:asset_id"))?;
            let position = position.trim().parse::<f32>().map_err(|_| {
                invalid_prop(node, property, format!("invalid position '{position}'"))
            })?;
            let clip_id = parse_asset_id(node, property, clip_id)?;
            if !clip_refs.contains(&clip_id) {
                clip_refs.push(clip_id);
            }
            let cursor_offset = *state_offset;
            *state_offset += 4;
            Ok(BlendEntry1D {
                position,
                clip_id,
                cursor_offset,
            })
        })
        .collect()
}

fn parse_blend_entries_2d(
    node: &crate::graph::ast::AstNode,
    property: &str,
    state_offset: &mut u32,
    clip_refs: &mut Vec<AssetId>,
) -> Result<Vec<BlendEntry2D>, CompileError> {
    let Some(raw) = get_prop_opt(node, property) else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    raw.split(';')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let (position, clip_id) = entry
                .split_once(':')
                .ok_or_else(|| invalid_prop(node, property, "entry must be x,y:asset_id"))?;
            let coords: Vec<f32> = position
                .split(',')
                .map(|part| {
                    part.trim().parse::<f32>().map_err(|_| {
                        invalid_prop(node, property, format!("invalid coordinate '{part}'"))
                    })
                })
                .collect::<Result<_, _>>()?;
            if coords.len() != 2 {
                return Err(invalid_prop(node, property, "entry position must have x,y"));
            }
            let clip_id = parse_asset_id(node, property, clip_id)?;
            if !clip_refs.contains(&clip_id) {
                clip_refs.push(clip_id);
            }
            let cursor_offset = *state_offset;
            *state_offset += 4;
            Ok(BlendEntry2D {
                position: [coords[0], coords[1]],
                clip_id,
                cursor_offset,
            })
        })
        .collect()
}

fn parse_fbik_effectors(
    node: &crate::graph::ast::AstNode,
    layout: &ParameterLayout,
) -> Result<Vec<FBIKEffector>, CompileError> {
    let Some(raw) = get_prop_opt(node, "effectors") else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    raw.split(';')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let parts: Vec<&str> = entry.split(':').map(str::trim).collect();
            if parts.len() != 7 {
                return Err(invalid_prop(
                    node,
                    "effectors",
                    "entry must be bone:target_pos_param:target_rot_param:position_alpha:rotation_alpha:strength:chain_depth",
                ));
            }
            Ok(FBIKEffector {
                bone_index: parts[0]
                    .parse::<u16>()
                    .map_err(|_| invalid_prop(node, "effectors", "invalid bone index"))?,
                target_position_param: resolve_vec3_param(layout, parts[1])?,
                target_rotation_param: resolve_vec3_param(layout, parts[2])?,
                position_alpha: parts[3]
                    .parse::<f32>()
                    .map_err(|_| invalid_prop(node, "effectors", "invalid position alpha"))?,
                rotation_alpha: parts[4]
                    .parse::<f32>()
                    .map_err(|_| invalid_prop(node, "effectors", "invalid rotation alpha"))?,
                strength: parts[5]
                    .parse::<f32>()
                    .map_err(|_| invalid_prop(node, "effectors", "invalid strength"))?,
                chain_depth: parts[6]
                    .parse::<u16>()
                    .map_err(|_| invalid_prop(node, "effectors", "invalid chain depth"))?,
            })
        })
        .collect()
}

fn parse_state_machine_states(
    node: &crate::graph::ast::AstNode,
) -> Result<Vec<State>, CompileError> {
    let Some(raw) = get_prop_opt(node, "states") else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    raw.split(';')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let parts: Vec<&str> = entry.split(':').map(str::trim).collect();
            if parts.len() < 2 || parts.len() > 3 {
                return Err(invalid_prop(
                    node,
                    "states",
                    "entry must be name:start..end[:tag|tag]",
                ));
            }
            let (start, end) = parts[1]
                .split_once("..")
                .ok_or_else(|| invalid_prop(node, "states", "state range must be start..end"))?;
            let start = start
                .parse::<u16>()
                .map_err(|_| invalid_prop(node, "states", "invalid range start"))?;
            let end = end
                .parse::<u16>()
                .map_err(|_| invalid_prop(node, "states", "invalid range end"))?;
            if start >= end {
                return Err(invalid_prop(
                    node,
                    "states",
                    "state range must not be empty",
                ));
            }
            let tags = parts
                .get(2)
                .map(|tags| {
                    tags.split('|')
                        .filter(|tag| !tag.trim().is_empty())
                        .map(|tag| tag.trim().to_string())
                        .collect()
                })
                .unwrap_or_default();
            Ok(State {
                name: parts[0].to_string(),
                sub_graph_range: start..end,
                tags,
            })
        })
        .collect()
}

fn parse_compare_op(op: &str) -> Result<CompareOp, String> {
    match op {
        ">" => Ok(CompareOp::Greater),
        "<" => Ok(CompareOp::Less),
        ">=" => Ok(CompareOp::GreaterEqual),
        "<=" => Ok(CompareOp::LessEqual),
        "==" | "=" => Ok(CompareOp::Equal),
        "!=" => Ok(CompareOp::NotEqual),
        other => Err(format!("unknown compare op '{other}'")),
    }
}

fn parse_transition_condition(
    node: &crate::graph::ast::AstNode,
    layout: &ParameterLayout,
    raw: &str,
) -> Result<TransitionCondition, CompileError> {
    let parts: Vec<&str> = raw.split(':').map(str::trim).collect();
    match parts.as_slice() {
        ["clip_ended"] | ["ClipEnded"] => Ok(TransitionCondition::ClipEnded),
        ["trigger", name] => Ok(TransitionCondition::Trigger {
            index: layout
                .trigger_index(name)
                .ok_or_else(|| CompileError::UnknownParameter((*name).to_string()))?,
        }),
        ["bool", name, expected] => Ok(TransitionCondition::BoolParam {
            index: layout
                .bool_index(name)
                .ok_or_else(|| CompileError::UnknownParameter((*name).to_string()))?,
            expected: expected
                .parse::<bool>()
                .map_err(|_| invalid_prop(node, "transitions", "invalid bool expected value"))?,
        }),
        ["float", name, op, threshold] => Ok(TransitionCondition::FloatCompare {
            index: resolve_float_param(layout, name)?,
            op: parse_compare_op(op).map_err(|err| invalid_prop(node, "transitions", err))?,
            threshold: threshold
                .parse::<f32>()
                .map_err(|_| invalid_prop(node, "transitions", "invalid float threshold"))?,
        }),
        ["int", name, op, threshold] => Ok(TransitionCondition::IntCompare {
            index: resolve_int_param(layout, name)?,
            op: parse_compare_op(op).map_err(|err| invalid_prop(node, "transitions", err))?,
            threshold: threshold
                .parse::<i32>()
                .map_err(|_| invalid_prop(node, "transitions", "invalid int threshold"))?,
        }),
        _ => Err(invalid_prop(
            node,
            "transitions",
            "condition must be clip_ended, trigger:name, bool:name:value, float:name:op:value, or int:name:op:value",
        )),
    }
}

fn parse_state_machine_transitions(
    node: &crate::graph::ast::AstNode,
    layout: &ParameterLayout,
) -> Result<Vec<Transition>, CompileError> {
    let Some(raw) = get_prop_opt(node, "transitions") else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    raw.split(';')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let parts: Vec<&str> = entry.split('|').map(str::trim).collect();
            if parts.len() != 5 {
                return Err(invalid_prop(
                    node,
                    "transitions",
                    "entry must be source>target|condition|duration|priority|interruptible",
                ));
            }
            let (source, target) = parts[0].split_once('>').ok_or_else(|| {
                invalid_prop(
                    node,
                    "transitions",
                    "transition endpoint must be source>target",
                )
            })?;
            let source =
                if source.eq_ignore_ascii_case("any") {
                    TransitionSource::Any
                } else {
                    TransitionSource::State(source.parse::<u16>().map_err(|_| {
                        invalid_prop(node, "transitions", "invalid source state index")
                    })?)
                };
            Ok(Transition {
                source,
                target: target
                    .parse::<u16>()
                    .map_err(|_| invalid_prop(node, "transitions", "invalid target state index"))?,
                condition: parse_transition_condition(node, layout, parts[1])?,
                duration: parts[2]
                    .parse::<f32>()
                    .map_err(|_| invalid_prop(node, "transitions", "invalid duration"))?,
                priority: parts[3]
                    .parse::<i16>()
                    .map_err(|_| invalid_prop(node, "transitions", "invalid priority"))?,
                interruptible: parts[4]
                    .parse::<bool>()
                    .map_err(|_| invalid_prop(node, "transitions", "invalid interruptible flag"))?,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Emit GraphNode
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn emit_node(
    node: &crate::graph::ast::AstNode,
    out: u8,
    slot_map: &HashMap<NodeId, u8>,
    input_map: &HashMap<(NodeId, String), NodeId>,
    layout: &ParameterLayout,
    state_offset: &mut u32,
    clip_refs: &mut Vec<AssetId>,
) -> Result<GraphNode, CompileError> {
    let id = node.id;

    match node.node_type.as_str() {
        "SampleClip" | "PlayClip" => {
            let clip_id = node.clip_ref.unwrap_or_default();
            if !clip_refs.contains(&clip_id) {
                clip_refs.push(clip_id);
            }

            let speed_param =
                get_prop_opt(node, "speed_param").and_then(|name| layout.float_index(name));

            let cursor_off = *state_offset;
            *state_offset += 4; // f32 cursor

            Ok(GraphNode::SampleClip {
                clip_id,
                cursor_offset: cursor_off,
                speed_param,
                out,
            })
        }

        "Blend" => {
            let a = resolve_input(id, "a", input_map, slot_map)?;
            let b = resolve_input(id, "b", input_map, slot_map)?;
            let param_name = get_prop(node, "alpha_param")?;
            let alpha_param = resolve_float_param(layout, param_name)?;

            Ok(GraphNode::Blend {
                a,
                b,
                alpha_param,
                out,
            })
        }

        "AdditiveBlend" => {
            let base = resolve_input(id, "base", input_map, slot_map)?;
            let additive = resolve_input(id, "additive", input_map, slot_map)?;
            let param_name = get_prop(node, "alpha_param")?;
            let alpha_param = resolve_float_param(layout, param_name)?;

            Ok(GraphNode::AdditiveBlend {
                base,
                additive,
                alpha_param,
                out,
            })
        }

        "LayerBlend" => {
            let base = resolve_input(id, "base", input_map, slot_map)?;
            let overlay = resolve_input(id, "overlay", input_map, slot_map)?;
            let param_name = get_prop(node, "alpha_param")?;
            let alpha_param = resolve_float_param(layout, param_name)?;
            let mask = parse_bone_mask(node, "mask_weights")?;

            Ok(GraphNode::LayerBlend {
                base,
                overlay,
                mask,
                alpha_param,
                out,
            })
        }

        "Select" => {
            let param_name = get_prop(node, "condition_param")?;
            let condition_param = resolve_int_param(layout, param_name)?;

            // Branches are connected as "branch_0", "branch_1", etc.
            let mut branches = Vec::new();
            let mut i = 0;
            loop {
                let port = format!("branch_{i}");
                match resolve_input_opt(id, &port, input_map, slot_map) {
                    Some(slot) => branches.push(slot),
                    None => break,
                }
                i += 1;
            }

            Ok(GraphNode::Select {
                condition_param,
                branches,
                out,
            })
        }

        "Mirror" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let mirror_map_id = node.clip_ref.unwrap_or_default();

            Ok(GraphNode::Mirror {
                input,
                mirror_map_id,
                out,
            })
        }

        "Inertialize" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let duration = get_prop_f32(node, "duration").unwrap_or(0.25);

            let so = *state_offset;
            *state_offset += 64; // inertialization state (velocity, offset, etc.)

            Ok(GraphNode::Inertialize {
                input,
                duration,
                state_offset: so,
                out,
            })
        }

        "IKTwoBone" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let target_param_name = get_prop(node, "target_param")?;
            let pole_param_name = get_prop(node, "pole_param")?;
            let blend_param_name = get_prop(node, "blend_weight")?;

            Ok(GraphNode::IKTwoBone {
                input,
                config: TwoBoneIKConfig {
                    root_bone: get_prop_u16(node, "root_bone")?,
                    mid_bone: get_prop_u16(node, "mid_bone")?,
                    tip_bone: get_prop_u16(node, "tip_bone")?,
                    target_param: resolve_vec3_param(layout, target_param_name)?,
                    pole_param: resolve_vec3_param(layout, pole_param_name)?,
                    blend_weight: resolve_float_param(layout, blend_param_name)?,
                },
                out,
            })
        }

        "MontageSlot" => {
            let source = resolve_input(id, "source", input_map, slot_map)?;
            let slot_name = get_prop(node, "slot_name").unwrap_or("Default").to_string();
            let mask = parse_bone_mask(node, "mask_weights")?;

            Ok(GraphNode::MontageSlot {
                slot_name,
                source,
                out,
                mask,
            })
        }

        "Output" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            Ok(GraphNode::Output { input })
        }

        "LookAt" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let target_param_name = get_prop(node, "target_param")?;
            let bone_chain = parse_u16_list(node, "bone_chain")?;
            let mut chain_weights = parse_f32_list(node, "chain_weights")?;
            if chain_weights.is_empty() && !bone_chain.is_empty() {
                chain_weights.resize(bone_chain.len(), 1.0);
            }

            Ok(GraphNode::LookAt {
                input,
                config: LookAtConfig {
                    bone_chain,
                    chain_weights,
                    target_param: resolve_vec3_param(layout, target_param_name)?,
                    clamp_horizontal: get_prop_f32(node, "clamp_horizontal").unwrap_or(90.0),
                    clamp_vertical: get_prop_f32(node, "clamp_vertical").unwrap_or(60.0),
                    speed: get_prop_f32(node, "speed").unwrap_or(10.0),
                },
                out,
            })
        }

        "FootPlacement" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let so = *state_offset;
            *state_offset += 32; // foot placement state

            Ok(GraphNode::FootPlacement {
                input,
                config: FootPlacementConfig {
                    left_foot_bone: get_prop_u16(node, "left_foot_bone").unwrap_or(0),
                    right_foot_bone: get_prop_u16(node, "right_foot_bone").unwrap_or(0),
                    left_ik_chain: parse_chain3(node, "left_ik_chain").unwrap_or([0; 3]),
                    right_ik_chain: parse_chain3(node, "right_ik_chain").unwrap_or([0; 3]),
                    hip_bone: get_prop_u16(node, "hip_bone").unwrap_or(0),
                    raycast_height: get_prop_f32(node, "raycast_height").unwrap_or(1.5),
                    raycast_distance: get_prop_f32(node, "raycast_distance").unwrap_or(2.0),
                    foot_offset: get_prop_f32(node, "foot_offset").unwrap_or(0.05),
                    hip_adjustment_speed: get_prop_f32(node, "hip_adjustment_speed").unwrap_or(5.0),
                    max_correction: get_prop_f32(node, "max_correction").unwrap_or(0.5),
                },
                state_offset: so,
                out,
            })
        }

        "FullBodyIK" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let root_behavior = match get_prop_opt(node, "root_behavior").unwrap_or("PrePull") {
                "PrePull" | "pre_pull" => FBIKRootBehavior::PrePull,
                "Pinned" | "pinned" => FBIKRootBehavior::Pinned,
                "Free" | "free" => FBIKRootBehavior::Free,
                other => {
                    return Err(invalid_prop(
                        node,
                        "root_behavior",
                        format!("expected PrePull, Pinned, or Free, got '{other}'"),
                    ))
                }
            };

            Ok(GraphNode::FullBodyIK {
                input,
                config: FullBodyIKConfig {
                    effectors: parse_fbik_effectors(node, layout)?,
                    bone_settings: Vec::new(),
                    solver: FBIKSolverSettings {
                        iterations: get_prop_opt(node, "iterations")
                            .and_then(|value| value.parse::<u8>().ok())
                            .unwrap_or(8),
                        mass_multiplier: get_prop_f32(node, "mass_multiplier").unwrap_or(1.0),
                        allow_stretch: get_prop_opt(node, "allow_stretch")
                            .and_then(|value| value.parse::<bool>().ok())
                            .unwrap_or(false),
                        max_angle: get_prop_f32(node, "max_angle").unwrap_or(45.0),
                        over_relaxation: get_prop_f32(node, "over_relaxation").unwrap_or(1.3),
                        root_behavior,
                    },
                },
                out,
            })
        }

        "IKChain" => {
            let input = resolve_input(id, "input", input_map, slot_map)?;
            let target_param_name = get_prop(node, "target_param")?;
            let blend_param_name = get_prop(node, "blend_weight")?;
            let solver = match get_prop_opt(node, "solver").unwrap_or("FABRIK") {
                "CCD" | "ccd" => ChainIKSolver::CCD,
                "FABRIK" | "fabrik" => ChainIKSolver::FABRIK,
                other => {
                    return Err(invalid_prop(
                        node,
                        "solver",
                        format!("expected CCD or FABRIK, got '{other}'"),
                    ))
                }
            };

            Ok(GraphNode::IKChain {
                input,
                config: ChainIKConfig {
                    bone_chain: parse_u16_list(node, "bone_chain")?,
                    target_param: resolve_vec3_param(layout, target_param_name)?,
                    pole_param: get_prop_opt(node, "pole_param")
                        .and_then(|name| layout.vec3_index(name)),
                    blend_weight: resolve_float_param(layout, blend_param_name)?,
                    max_iterations: get_prop_opt(node, "max_iterations")
                        .and_then(|value| value.parse::<u8>().ok())
                        .unwrap_or(10),
                    convergence_threshold: get_prop_f32(node, "convergence_threshold")
                        .unwrap_or(0.001),
                    solver,
                },
                out,
            })
        }

        "BlendSpace1D" => {
            let param_name = get_prop(node, "param")?;
            let param = resolve_float_param(layout, param_name)?;

            Ok(GraphNode::BlendSpace1D {
                entries: parse_blend_entries_1d(node, "entries", state_offset, clip_refs)?,
                param,
                sync: None,
                out,
            })
        }

        "BlendSpace2D" => {
            let param_x_name = get_prop(node, "param_x")?;
            let param_y_name = get_prop(node, "param_y")?;
            let param_x = resolve_float_param(layout, param_x_name)?;
            let param_y = resolve_float_param(layout, param_y_name)?;

            Ok(GraphNode::BlendSpace2D {
                entries: parse_blend_entries_2d(node, "entries", state_offset, clip_refs)?,
                param_x,
                param_y,
                sync: None,
                out,
            })
        }

        "StateMachine" => {
            let so = *state_offset;
            *state_offset += STATE_MACHINE_STATE_BYTES;

            Ok(GraphNode::StateMachine {
                states: parse_state_machine_states(node)?,
                transitions: parse_state_machine_transitions(node, layout)?,
                state_offset: so,
                out,
            })
        }

        "MotionMatch" => {
            let db_id = node.clip_ref.unwrap_or_default();
            let so = *state_offset;
            *state_offset += 16; // motion match state

            Ok(GraphNode::MotionMatch {
                db_id,
                config: MotionMatchConfig {
                    pose_weight: get_prop_f32(node, "pose_weight").unwrap_or(1.0),
                    trajectory_weight: get_prop_f32(node, "trajectory_weight").unwrap_or(1.0),
                    query_rate: 1,
                    inertialize_duration: get_prop_f32(node, "inertialize_duration")
                        .unwrap_or(0.15),
                    change_threshold: get_prop_f32(node, "change_threshold").unwrap_or(0.1),
                    async_queries: false,
                },
                state_offset: so,
                out,
            })
        }

        other => Err(CompileError::UnknownNodeType(other.to_string())),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::ast::*;

    fn make_node(id: u64, node_type: &str) -> AstNode {
        AstNode {
            id,
            node_type: node_type.into(),
            position: [0.0, 0.0],
            properties: std::collections::HashMap::new(),
            clip_ref: None,
        }
    }

    fn make_node_with_props(id: u64, node_type: &str, props: Vec<(&str, &str)>) -> AstNode {
        let mut properties = std::collections::HashMap::new();
        for (k, v) in props {
            properties.insert(k.to_string(), v.to_string());
        }
        AstNode {
            id,
            node_type: node_type.into(),
            position: [0.0, 0.0],
            properties,
            clip_ref: None,
        }
    }

    #[test]
    fn test_compile_empty_graph() {
        let ast = GraphAst::new(AssetId::default());
        let result = compile(&ast);
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), CompileError::EmptyGraph));
    }

    #[test]
    fn test_compile_no_output() {
        let ast = GraphAst {
            nodes: vec![make_node(1, "SampleClip")],
            connections: Vec::new(),
            parameters: Vec::new(),
            skeleton_id: AssetId::default(),
        };
        let result = compile(&ast);
        assert!(matches!(result.unwrap_err(), CompileError::NoOutput));
    }

    #[test]
    fn test_compile_simple_playback() {
        // PlayClip → Output
        let ast = GraphAst {
            nodes: vec![make_node(1, "PlayClip"), make_node(2, "Output")],
            connections: vec![AstConnection {
                from_node: 1,
                from_port: "pose".into(),
                to_node: 2,
                to_port: "input".into(),
            }],
            parameters: Vec::new(),
            skeleton_id: AssetId::default(),
        };

        let result = compile(&ast).expect("should compile");
        assert_eq!(result.nodes.len(), 2);
        assert!(matches!(result.nodes[0], GraphNode::SampleClip { .. }));
        assert!(matches!(result.nodes[1], GraphNode::Output { .. }));
        assert_eq!(result.state_size, 4); // one f32 cursor
        assert_eq!(result.max_concurrent_poses, 1); // one slot for SampleClip
    }

    #[test]
    fn test_compile_blend() {
        // PlayClip(1) → Blend(3).a
        // PlayClip(2) → Blend(3).b
        // Blend(3)    → Output(4).input
        let ast = GraphAst {
            nodes: vec![
                make_node(1, "PlayClip"),
                make_node(2, "PlayClip"),
                make_node_with_props(3, "Blend", vec![("alpha_param", "blend")]),
                make_node(4, "Output"),
            ],
            connections: vec![
                AstConnection {
                    from_node: 1,
                    from_port: "pose".into(),
                    to_node: 3,
                    to_port: "a".into(),
                },
                AstConnection {
                    from_node: 2,
                    from_port: "pose".into(),
                    to_node: 3,
                    to_port: "b".into(),
                },
                AstConnection {
                    from_node: 3,
                    from_port: "out".into(),
                    to_node: 4,
                    to_port: "input".into(),
                },
            ],
            parameters: vec![AstParameter {
                name: "blend".into(),
                param_type: AstParameterType::Float,
                default_value: AstParameterDefault::Float(0.5),
            }],
            skeleton_id: AssetId::default(),
        };

        let result = compile(&ast).expect("should compile");
        assert_eq!(result.nodes.len(), 4);
        assert!(matches!(result.nodes[2], GraphNode::Blend { .. }));
        assert!(matches!(result.nodes[3], GraphNode::Output { .. }));
        assert_eq!(result.parameter_layout.float_count(), 1);
    }

    #[test]
    fn test_compile_cycle_detected() {
        let ast = GraphAst {
            nodes: vec![
                make_node(1, "PlayClip"),
                make_node_with_props(2, "Blend", vec![("alpha_param", "x")]),
                make_node(3, "Output"),
            ],
            connections: vec![
                AstConnection {
                    from_node: 1,
                    from_port: "pose".into(),
                    to_node: 2,
                    to_port: "a".into(),
                },
                AstConnection {
                    from_node: 2,
                    from_port: "out".into(),
                    to_node: 1,
                    to_port: "input".into(),
                },
            ],
            parameters: vec![AstParameter {
                name: "x".into(),
                param_type: AstParameterType::Float,
                default_value: AstParameterDefault::Float(0.0),
            }],
            skeleton_id: AssetId::default(),
        };
        let result = compile(&ast);
        assert!(matches!(result.unwrap_err(), CompileError::CycleDetected));
    }

    #[test]
    fn test_compile_unknown_node_type() {
        let ast = GraphAst {
            nodes: vec![make_node(1, "FooBar"), make_node(2, "Output")],
            connections: vec![AstConnection {
                from_node: 1,
                from_port: "pose".into(),
                to_node: 2,
                to_port: "input".into(),
            }],
            parameters: Vec::new(),
            skeleton_id: AssetId::default(),
        };
        let result = compile(&ast);
        assert!(matches!(
            result.unwrap_err(),
            CompileError::UnknownNodeType(_)
        ));
    }

    #[test]
    fn test_compile_parameter_layout() {
        let ast = GraphAst {
            nodes: vec![make_node(1, "PlayClip"), make_node(2, "Output")],
            connections: vec![AstConnection {
                from_node: 1,
                from_port: "pose".into(),
                to_node: 2,
                to_port: "input".into(),
            }],
            parameters: vec![
                AstParameter {
                    name: "speed".into(),
                    param_type: AstParameterType::Float,
                    default_value: AstParameterDefault::Float(1.0),
                },
                AstParameter {
                    name: "grounded".into(),
                    param_type: AstParameterType::Bool,
                    default_value: AstParameterDefault::Bool(false),
                },
                AstParameter {
                    name: "combo".into(),
                    param_type: AstParameterType::Int,
                    default_value: AstParameterDefault::Int(0),
                },
                AstParameter {
                    name: "jump".into(),
                    param_type: AstParameterType::Trigger,
                    default_value: AstParameterDefault::Trigger,
                },
                AstParameter {
                    name: "aim".into(),
                    param_type: AstParameterType::Vec3,
                    default_value: AstParameterDefault::Vec3([0.0, 0.0, 1.0]),
                },
            ],
            skeleton_id: AssetId::default(),
        };

        let result = compile(&ast).expect("should compile");
        assert_eq!(result.parameter_layout.float_count(), 1);
        assert_eq!(result.parameter_layout.bool_count(), 1);
        assert_eq!(result.parameter_layout.int_count(), 1);
        assert_eq!(result.parameter_layout.trigger_count(), 1);
        assert_eq!(result.parameter_layout.vec3_count(), 1);
    }
}
