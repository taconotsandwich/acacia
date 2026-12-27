//! Lowering an authored `"acacia.animation2d"` [`GraphDocument`] into an
//! [`AnimationGraph2DDescriptor`].

use std::collections::HashMap;

use acacia_animation_core::engine::bone_mask_from_weights;
use acacia_animation_core::{
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind,
    AnimationSlotDescriptor, AnimationSlotId, BoneMask, LoopMode, SyncGroupConfig,
};
use acacia_core::AssetId;
use acacia_graph::{
    GRAPH_REQUIRED_PROPERTY, GraphCompileError, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphEdge,
    GraphElementId, GraphNode, GraphValue, NodeId, VariableId,
};
use acacia_value::Value;

use crate::graph::descriptor::{
    AnimationBlendSpace1DEntry2D, AnimationBlendSpace2DEntry2D, AnimationGraph2DDescriptor, AnimationNode2DDescriptor,
    AnimationNodeSource2D, AnimationState2DDescriptor,
};

use super::keys::AnimationGraph2DDescriptorKeys as Keys;

pub(super) struct LoweredAnimationGraph2D {
    pub(super) descriptor: AnimationGraph2DDescriptor,
    pub(super) source_node_by_id: HashMap<AnimationNodeId, NodeId>,
    pub(super) variable_by_parameter: HashMap<AnimationParameterId, VariableId>,
    pub(super) source_node_by_slot: HashMap<AnimationSlotId, NodeId>,
}

type LowerResult<T> = Result<T, Box<GraphDiagnostic>>;

pub(super) fn lower(graph: &GraphDocument) -> Result<LoweredAnimationGraph2D, GraphCompileError> {
    lower_inner(graph).map_err(|diagnostic| {
        let mut diagnostics = GraphDiagnostics::new();
        diagnostics.push(*diagnostic);
        GraphCompileError {
            message: "2D Animation Graph lowering failed".to_string(),
            diagnostics,
        }
    })
}

fn lower_inner(graph: &GraphDocument) -> LowerResult<LoweredAnimationGraph2D> {
    let skeleton_id = read_skeleton_id(graph)?;
    let (parameters, parameter_ids) = lower_parameters(graph)?;
    let (slots, slot_by_node) = lower_slots(graph)?;
    let variable_by_parameter: HashMap<_, _> = parameter_ids.iter().map(|(v, p)| (*p, *v)).collect();
    let mut source_node_by_slot = HashMap::new();
    for node in &graph.nodes {
        if let Some(slot) = slot_by_node.get(&node.id) {
            source_node_by_slot.entry(*slot).or_insert(node.id);
        }
    }

    let output_nodes: Vec<&GraphNode> = graph
        .nodes
        .iter()
        .filter(|n| n.kind.key.as_str() == Keys::NODE_OUTPUT)
        .collect();
    let output_node = match output_nodes.as_slice() {
        [] => {
            return Err(Box::new(GraphDiagnostic::error(
                "animation2d.output_missing",
                "2D Animation Graph requires exactly one Output node",
            )));
        }
        [out] => *out,
        many => {
            return Err(Box::new(
                GraphDiagnostic::error(
                    "animation2d.output_multiple",
                    "2D Animation Graph has more than one Output node",
                )
                .with_element(GraphElementId::Node(many[1].id)),
            ));
        }
    };

    let mut node_ids = HashMap::new();
    let mut source_node_by_id = HashMap::new();
    for (idx, node) in graph
        .nodes
        .iter()
        .filter(|n| n.kind.key.as_str() != Keys::NODE_OUTPUT)
        .enumerate()
    {
        let raw_id = u32::try_from(idx + 1).map_err(|_| {
            Box::new(GraphDiagnostic::error(
                "animation2d.too_many_nodes",
                "2D Animation Graph exceeds descriptor node limit",
            ))
        })?;
        let id = AnimationNodeId(raw_id);
        node_ids.insert(node.id, id);
        source_node_by_id.insert(id, node.id);
    }

    let ctx = LowerCtx {
        graph,
        node_ids: &node_ids,
        parameter_ids: &parameter_ids,
        slot_by_node: &slot_by_node,
    };
    let mut nodes = Vec::with_capacity(node_ids.len());
    for node in &graph.nodes {
        if let Some(&id) = node_ids.get(&node.id) {
            nodes.push(lower_node(node, id, &ctx)?);
        }
    }

    let output = ctx.single_input(output_node, Keys::PORT_OUTPUT_INPUT)?;
    let mut source_nodes: Vec<AnimationNodeSource2D> = source_node_by_id
        .iter()
        .map(|(&node, &source)| AnimationNodeSource2D {
            node,
            source: source.value(),
        })
        .collect();
    source_nodes.sort_by_key(|s| s.node.0);

    Ok(LoweredAnimationGraph2D {
        descriptor: AnimationGraph2DDescriptor {
            skeleton_id,
            parameters,
            slots,
            nodes,
            output,
            source_nodes,
        },
        source_node_by_id,
        variable_by_parameter,
        source_node_by_slot,
    })
}

struct LowerCtx<'a> {
    graph: &'a GraphDocument,
    node_ids: &'a HashMap<NodeId, AnimationNodeId>,
    parameter_ids: &'a HashMap<VariableId, AnimationParameterId>,
    slot_by_node: &'a HashMap<NodeId, AnimationSlotId>,
}

impl LowerCtx<'_> {
    fn incoming_edges(&self, node: &GraphNode, port_key: &str) -> Vec<&GraphEdge> {
        let Some(port) = node.ports.iter().find(|p| p.definition.key.as_str() == port_key) else {
            return Vec::new();
        };
        let mut edges: Vec<&GraphEdge> = self
            .graph
            .edges
            .iter()
            .filter(|e| e.to.node == node.id && e.to.port == Some(port.id))
            .collect();
        edges.sort_by_key(|e| e.order.unwrap_or(i32::MAX));
        edges
    }

    fn single_input(&self, node: &GraphNode, port_key: &str) -> LowerResult<AnimationNodeId> {
        let edges = self.incoming_edges(node, port_key);
        let [edge] = edges.as_slice() else {
            return Err(Box::new(
                GraphDiagnostic::error(
                    "animation2d.port_connection",
                    format!("port '{port_key}' requires exactly one incoming pose edge"),
                )
                .with_element(GraphElementId::Node(node.id)),
            ));
        };
        self.node_ids.get(&edge.from.node).copied().ok_or_else(|| {
            Box::new(
                GraphDiagnostic::error("animation2d.unknown_source", "edge references unknown source node")
                    .with_element(GraphElementId::Node(node.id)),
            )
        })
    }
}

fn read_skeleton_id(graph: &GraphDocument) -> LowerResult<AssetId> {
    let Some(val) = graph
        .settings
        .iter()
        .find_map(|(k, v)| (k.as_str() == Keys::PROPERTY_SKELETON).then_some(v))
    else {
        return Ok(AssetId::NIL);
    };
    match val {
        GraphValue::Asset(asset) => Ok(asset.asset),
        _ => Err(Box::new(GraphDiagnostic::error(
            "animation2d.invalid_skeleton",
            "graph skeleton setting must be an asset reference",
        ))),
    }
}

fn lower_parameters(
    graph: &GraphDocument,
) -> LowerResult<(
    Vec<AnimationParameterDescriptor>,
    HashMap<VariableId, AnimationParameterId>,
)> {
    let mut vars: Vec<_> = graph.variables.iter().collect();
    vars.sort_by_key(|v| v.order);
    let mut params = Vec::with_capacity(vars.len());
    let mut map = HashMap::with_capacity(vars.len());
    for (idx, var) in vars.into_iter().enumerate() {
        let id = AnimationParameterId((idx + 1) as u32);
        let (kind, default_value) = match var.data_type.key.as_str() {
            Keys::TYPE_FLOAT => {
                let f = match &var.default_value {
                    Some(GraphValue::F64(v)) => *v,
                    Some(GraphValue::I64(v)) => *v as f64,
                    None => 0.0,
                    _ => {
                        return Err(Box::new(
                            GraphDiagnostic::error(
                                "animation2d.variable_default",
                                "float variable needs numeric default",
                            )
                            .with_element(GraphElementId::Variable(var.id)),
                        ));
                    }
                };
                (AnimationParameterKind::Float, Value::Float(f))
            }
            Keys::TYPE_BOOL => {
                let b = match &var.default_value {
                    Some(GraphValue::Bool(v)) => *v,
                    None => false,
                    _ => {
                        return Err(Box::new(
                            GraphDiagnostic::error("animation2d.variable_default", "bool variable needs bool default")
                                .with_element(GraphElementId::Variable(var.id)),
                        ));
                    }
                };
                (AnimationParameterKind::Bool, Value::Bool(b))
            }
            Keys::TYPE_INT => {
                let i = match &var.default_value {
                    Some(GraphValue::I64(v)) => *v,
                    None => 0,
                    _ => {
                        return Err(Box::new(
                            GraphDiagnostic::error(
                                "animation2d.variable_default",
                                "int variable needs integer default",
                            )
                            .with_element(GraphElementId::Variable(var.id)),
                        ));
                    }
                };
                (AnimationParameterKind::Int, Value::Int(i))
            }
            Keys::TYPE_TRIGGER => (AnimationParameterKind::Trigger, Value::Bool(false)),
            other => {
                return Err(Box::new(
                    GraphDiagnostic::error(
                        "animation2d.unsupported_variable_type",
                        format!("unsupported 2D animation graph variable type '{other}'"),
                    )
                    .with_element(GraphElementId::Variable(var.id)),
                ));
            }
        };
        params.push(AnimationParameterDescriptor {
            id,
            name: var.name.clone(),
            kind,
            default_value,
        });
        map.insert(var.id, id);
    }
    Ok((params, map))
}

fn lower_slots(graph: &GraphDocument) -> LowerResult<(Vec<AnimationSlotDescriptor>, HashMap<NodeId, AnimationSlotId>)> {
    let mut slots = Vec::new();
    let mut id_by_name: HashMap<String, AnimationSlotId> = HashMap::new();
    let mut slot_by_node = HashMap::new();
    for node in &graph.nodes {
        if node.kind.key.as_str() != Keys::NODE_MONTAGE_SLOT {
            continue;
        }
        let name = required_string(node, Keys::PROPERTY_SLOT_NAME)?;
        let slot_id = *id_by_name.entry(name.clone()).or_insert_with(|| {
            let id = AnimationSlotId((slots.len() + 1) as u32);
            slots.push(AnimationSlotDescriptor { id, name });
            id
        });
        slot_by_node.insert(node.id, slot_id);
    }
    Ok((slots, slot_by_node))
}

fn lower_node(node: &GraphNode, id: AnimationNodeId, ctx: &LowerCtx<'_>) -> LowerResult<AnimationNode2DDescriptor> {
    match node.kind.key.as_str() {
        Keys::NODE_REST_POSE => Ok(AnimationNode2DDescriptor::RestPose { id }),
        Keys::NODE_PLAY_CLIP => Ok(AnimationNode2DDescriptor::Clip {
            id,
            clip_id: required_asset(node, Keys::PROPERTY_CLIP)?,
            loop_mode: parse_loop_mode(string_or(node, Keys::PROPERTY_LOOP_MODE, "Loop")?)?,
            speed: f32_or(node, Keys::PROPERTY_SPEED, 1.0)?,
            speed_parameter: optional_param(node, Keys::PROPERTY_SPEED_PARAM, ctx.parameter_ids)?,
        }),
        Keys::NODE_BLEND2 => Ok(AnimationNode2DDescriptor::Blend2 {
            id,
            a: ctx.single_input(node, Keys::PORT_BLEND2_A)?,
            b: ctx.single_input(node, Keys::PORT_BLEND2_B)?,
            alpha: f32_or(node, Keys::PROPERTY_ALPHA, 0.5)?,
            alpha_parameter: optional_param(node, Keys::PROPERTY_ALPHA_PARAM, ctx.parameter_ids)?,
            mask: optional_mask(node)?,
        }),
        Keys::NODE_ADDITIVE => Ok(AnimationNode2DDescriptor::Additive {
            id,
            base: ctx.single_input(node, Keys::PORT_ADDITIVE_BASE)?,
            additive: ctx.single_input(node, Keys::PORT_ADDITIVE_ADDITIVE)?,
            alpha: f32_or(node, Keys::PROPERTY_ALPHA, 1.0)?,
            alpha_parameter: optional_param(node, Keys::PROPERTY_ALPHA_PARAM, ctx.parameter_ids)?,
            mask: optional_mask(node)?,
        }),
        Keys::NODE_BLEND_SPACE_1D => Ok(AnimationNode2DDescriptor::BlendSpace1D {
            id,
            parameter: required_param(node, Keys::PROPERTY_PARAM, ctx.parameter_ids)?,
            entries: read_entries_1d(node)?,
            sync: read_sync_group(node)?,
        }),
        Keys::NODE_BLEND_SPACE_2D => Ok(AnimationNode2DDescriptor::BlendSpace2D {
            id,
            x_parameter: required_param(node, Keys::PROPERTY_PARAM_X, ctx.parameter_ids)?,
            y_parameter: required_param(node, Keys::PROPERTY_PARAM_Y, ctx.parameter_ids)?,
            entries: read_entries_2d(node)?,
            sync: read_sync_group(node)?,
        }),
        Keys::NODE_PLAYBACK_CHANNEL => {
            let state_names = read_state_list(node)?;
            let edges = ctx.incoming_edges(node, Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE);
            if state_names.len() != edges.len() {
                return Err(Box::new(
                    GraphDiagnostic::error(
                        "animation2d.channel_state_count",
                        format!(
                            "playback channel declares {} state(s) but has {} incoming pose edge(s)",
                            state_names.len(),
                            edges.len()
                        ),
                    )
                    .with_element(GraphElementId::Node(node.id)),
                ));
            }
            let mut states = Vec::with_capacity(state_names.len());
            for ((name, tags), edge) in state_names.into_iter().zip(edges) {
                let pose = ctx.node_ids.get(&edge.from.node).copied().ok_or_else(|| {
                    Box::new(
                        GraphDiagnostic::error("animation2d.unknown_source", "state edge references unknown node")
                            .with_element(GraphElementId::Node(node.id)),
                    )
                })?;
                states.push(AnimationState2DDescriptor { name, pose, tags });
            }
            Ok(AnimationNode2DDescriptor::PlaybackChannel { id, states })
        }
        Keys::NODE_MONTAGE_SLOT => {
            let slot = *ctx.slot_by_node.get(&node.id).ok_or_else(|| {
                Box::new(
                    GraphDiagnostic::error("animation2d.missing_slot", "montage slot has no resolved slot id")
                        .with_element(GraphElementId::Node(node.id)),
                )
            })?;
            Ok(AnimationNode2DDescriptor::MontageSlot {
                id,
                slot,
                source: ctx.single_input(node, Keys::PORT_MONTAGE_SLOT_SOURCE)?,
                mask: optional_mask(node)?,
            })
        }
        other => Err(Box::new(
            GraphDiagnostic::error(
                "animation2d.unknown_node_kind",
                format!("unsupported node kind '{other}'"),
            )
            .with_element(GraphElementId::Node(node.id)),
        )),
    }
}

pub(super) fn prop<'a>(node: &'a GraphNode, key: &str) -> Option<&'a GraphValue> {
    node.properties
        .iter()
        .find_map(|(k, v)| (k.as_str() == key).then_some(v))
}

fn required_prop<'a>(node: &'a GraphNode, key: &str) -> LowerResult<&'a GraphValue> {
    prop(node, key).ok_or_else(|| {
        Box::new(
            GraphDiagnostic::error(GRAPH_REQUIRED_PROPERTY, format!("missing required property '{key}'"))
                .with_element(GraphElementId::Node(node.id)),
        )
    })
}

fn required_asset(node: &GraphNode, key: &str) -> LowerResult<AssetId> {
    match required_prop(node, key)? {
        GraphValue::Asset(a) if a.asset != AssetId::NIL => Ok(a.asset),
        _ => Err(Box::new(
            GraphDiagnostic::error(
                "animation2d.invalid_asset",
                format!("property '{key}' requires an asset"),
            )
            .with_element(GraphElementId::Node(node.id)),
        )),
    }
}

pub(super) fn string_or(node: &GraphNode, key: &str, default: &str) -> LowerResult<String> {
    match prop(node, key) {
        None => Ok(default.to_owned()),
        Some(GraphValue::String(s)) => Ok(s.clone()),
        _ => Err(Box::new(
            GraphDiagnostic::error(
                "animation2d.invalid_string",
                format!("property '{key}' must be a string"),
            )
            .with_element(GraphElementId::Node(node.id)),
        )),
    }
}

fn required_string(node: &GraphNode, key: &str) -> LowerResult<String> {
    match required_prop(node, key)? {
        GraphValue::String(s) if !s.trim().is_empty() => Ok(s.clone()),
        _ => Err(Box::new(
            GraphDiagnostic::error(
                "animation2d.invalid_string",
                format!("property '{key}' requires a non-empty string"),
            )
            .with_element(GraphElementId::Node(node.id)),
        )),
    }
}

fn f32_or(node: &GraphNode, key: &str, default: f32) -> LowerResult<f32> {
    match prop(node, key) {
        None => Ok(default),
        Some(GraphValue::F64(v)) if v.is_finite() => Ok(*v as f32),
        Some(GraphValue::I64(v)) => Ok(*v as f32),
        _ => Err(Box::new(
            GraphDiagnostic::error(
                "animation2d.invalid_number",
                format!("property '{key}' must be a finite number"),
            )
            .with_element(GraphElementId::Node(node.id)),
        )),
    }
}

fn required_param(
    node: &GraphNode,
    key: &str,
    map: &HashMap<VariableId, AnimationParameterId>,
) -> LowerResult<AnimationParameterId> {
    match required_prop(node, key)? {
        GraphValue::Variable(var) => map.get(var).copied().ok_or_else(|| {
            Box::new(
                GraphDiagnostic::error(
                    "animation2d.unknown_variable",
                    format!("property '{key}' references unknown variable"),
                )
                .with_element(GraphElementId::Node(node.id)),
            )
        }),
        _ => Err(Box::new(
            GraphDiagnostic::error(
                "animation2d.invalid_parameter",
                format!("property '{key}' must reference a variable"),
            )
            .with_element(GraphElementId::Node(node.id)),
        )),
    }
}

fn optional_param(
    node: &GraphNode,
    key: &str,
    map: &HashMap<VariableId, AnimationParameterId>,
) -> LowerResult<Option<AnimationParameterId>> {
    match prop(node, key) {
        None => Ok(None),
        Some(v) if v.is_nil_reference() => Ok(None),
        Some(GraphValue::Variable(var)) => map.get(var).copied().map(Some).ok_or_else(|| {
            Box::new(
                GraphDiagnostic::error(
                    "animation2d.unknown_variable",
                    format!("property '{key}' references unknown variable"),
                )
                .with_element(GraphElementId::Node(node.id)),
            )
        }),
        _ => Err(Box::new(
            GraphDiagnostic::error(
                "animation2d.invalid_parameter",
                format!("property '{key}' must reference a variable"),
            )
            .with_element(GraphElementId::Node(node.id)),
        )),
    }
}

fn optional_mask(node: &GraphNode) -> LowerResult<Option<BoneMask>> {
    let Some(val) = prop(node, Keys::PROPERTY_MASK_WEIGHTS) else {
        return Ok(None);
    };
    let GraphValue::List(list) = val else {
        return Err(Box::new(
            GraphDiagnostic::error("animation2d.invalid_mask", "bone mask weights must be a list")
                .with_element(GraphElementId::Node(node.id)),
        ));
    };
    if list.values.is_empty() {
        return Ok(None);
    }
    let mut weights = Vec::with_capacity(list.values.len());
    for item in &list.values {
        let w = match item {
            GraphValue::F64(v) if v.is_finite() => *v as f32,
            GraphValue::I64(v) => *v as f32,
            _ => {
                return Err(Box::new(
                    GraphDiagnostic::error("animation2d.invalid_mask", "bone mask weights must be finite numbers")
                        .with_element(GraphElementId::Node(node.id)),
                ));
            }
        };
        weights.push(w.clamp(0.0, 1.0));
    }
    Ok(Some(bone_mask_from_weights(weights)))
}

fn read_sync_group(node: &GraphNode) -> LowerResult<Option<SyncGroupConfig>> {
    let group_name = string_or(node, Keys::PROPERTY_SYNC_GROUP, "")?;
    if group_name.trim().is_empty() {
        return Ok(None);
    }
    let marker_based = match prop(node, Keys::PROPERTY_SYNC_MARKER_BASED) {
        None => false,
        Some(GraphValue::Bool(b)) => *b,
        _ => {
            return Err(Box::new(
                GraphDiagnostic::error("animation2d.invalid_sync", "sync_marker_based must be a bool")
                    .with_element(GraphElementId::Node(node.id)),
            ));
        }
    };
    Ok(Some(SyncGroupConfig {
        group_name,
        marker_based,
    }))
}

fn parse_loop_mode(name: String) -> LowerResult<LoopMode> {
    match name.as_str() {
        "Once" => Ok(LoopMode::Once),
        "Loop" | "" => Ok(LoopMode::Loop),
        "PingPong" => Ok(LoopMode::PingPong),
        other => Err(Box::new(GraphDiagnostic::error(
            "animation2d.invalid_loop_mode",
            format!("unknown LoopMode '{other}'"),
        ))),
    }
}

fn read_entries_1d(node: &GraphNode) -> LowerResult<Vec<AnimationBlendSpace1DEntry2D>> {
    let Some(GraphValue::List(list)) = prop(node, Keys::PROPERTY_ENTRIES) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(list.values.len());
    for item in &list.values {
        let GraphValue::Map(map) = item else {
            return Err(Box::new(
                GraphDiagnostic::error("animation2d.invalid_entry", "1D blend space entry must be a map")
                    .with_element(GraphElementId::Node(node.id)),
            ));
        };
        let position = match map.values.get("position") {
            Some(GraphValue::F64(v)) if v.is_finite() => *v as f32,
            Some(GraphValue::I64(v)) => *v as f32,
            _ => {
                return Err(Box::new(
                    GraphDiagnostic::error("animation2d.invalid_entry", "1D entry needs finite 'position'")
                        .with_element(GraphElementId::Node(node.id)),
                ));
            }
        };
        let clip_id = match map.values.get("clip") {
            Some(GraphValue::Asset(a)) if a.asset != AssetId::NIL => a.asset,
            _ => {
                return Err(Box::new(
                    GraphDiagnostic::error("animation2d.invalid_entry", "1D entry needs non-nil 'clip'")
                        .with_element(GraphElementId::Node(node.id)),
                ));
            }
        };
        let loop_mode = match map.values.get("loop_mode") {
            Some(GraphValue::String(s)) => parse_loop_mode(s.clone())?,
            _ => LoopMode::Loop,
        };
        out.push(AnimationBlendSpace1DEntry2D {
            position,
            clip_id,
            loop_mode,
        });
    }
    Ok(out)
}

fn read_entries_2d(node: &GraphNode) -> LowerResult<Vec<AnimationBlendSpace2DEntry2D>> {
    let Some(GraphValue::List(list)) = prop(node, Keys::PROPERTY_ENTRIES) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(list.values.len());
    for item in &list.values {
        let GraphValue::Map(map) = item else {
            return Err(Box::new(
                GraphDiagnostic::error("animation2d.invalid_entry", "2D blend space entry must be a map")
                    .with_element(GraphElementId::Node(node.id)),
            ));
        };
        let position = match map.values.get("position") {
            Some(GraphValue::Vec2(v)) if v[0].is_finite() && v[1].is_finite() => [v[0] as f32, v[1] as f32],
            _ => {
                return Err(Box::new(
                    GraphDiagnostic::error("animation2d.invalid_entry", "2D entry needs finite Vec2 'position'")
                        .with_element(GraphElementId::Node(node.id)),
                ));
            }
        };
        let clip_id = match map.values.get("clip") {
            Some(GraphValue::Asset(a)) if a.asset != AssetId::NIL => a.asset,
            _ => {
                return Err(Box::new(
                    GraphDiagnostic::error("animation2d.invalid_entry", "2D entry needs non-nil 'clip'")
                        .with_element(GraphElementId::Node(node.id)),
                ));
            }
        };
        let loop_mode = match map.values.get("loop_mode") {
            Some(GraphValue::String(s)) => parse_loop_mode(s.clone())?,
            _ => LoopMode::Loop,
        };
        out.push(AnimationBlendSpace2DEntry2D {
            position,
            clip_id,
            loop_mode,
        });
    }
    Ok(out)
}

pub(super) fn read_state_list(node: &GraphNode) -> LowerResult<Vec<(String, Vec<String>)>> {
    let Some(GraphValue::List(list)) = prop(node, Keys::PROPERTY_STATES) else {
        return Ok(Vec::new());
    };
    let mut states = Vec::with_capacity(list.values.len());
    for item in &list.values {
        let GraphValue::Map(map) = item else {
            return Err(Box::new(
                GraphDiagnostic::error("animation2d.invalid_state", "playback channel state must be a map")
                    .with_element(GraphElementId::Node(node.id)),
            ));
        };
        let name = match map.values.get("name") {
            Some(GraphValue::String(s)) if !s.trim().is_empty() => s.clone(),
            _ => {
                return Err(Box::new(
                    GraphDiagnostic::error(
                        "animation2d.invalid_state",
                        "playback channel state needs non-empty 'name'",
                    )
                    .with_element(GraphElementId::Node(node.id)),
                ));
            }
        };
        let mut tags = Vec::new();
        if let Some(GraphValue::List(tag_list)) = map.values.get("tags") {
            for t in &tag_list.values {
                if let GraphValue::String(s) = t
                    && !s.trim().is_empty()
                {
                    tags.push(s.clone());
                }
            }
        }
        states.push((name, tags));
    }
    Ok(states)
}
