use std::collections::HashMap;

use acacia_graph::{
    GraphCompileFailure, GraphDiagnostic, GraphDocument, GraphEdge, GraphElementId, GraphNode,
    GraphValue, NodeId, VariableId,
};

use crate::graph::descriptor::{
    AnimationChainIKDescriptor, AnimationGraphDescriptor, AnimationLookAtDescriptor,
    AnimationMotionMatchDescriptor, AnimationNodeDescriptor, AnimationNodeId, AnimationNodeSource,
    AnimationParameterId, AnimationSlotId, AnimationTwoBoneIKDescriptor,
};
use crate::graph::node::{
    ChainIKSolver, DEFAULT_STEERING_HALF_LIFE, FBIKRootBehavior, FBIKSolverSettings,
    FootPlacementConfig,
};

use super::complex;
use super::document::{lower_parameters, lower_slots, skeleton_id};
use super::keys::AnimationGraphDescriptorKeys as Keys;
use super::schema::{conform, node_unsupported};
use super::values::*;

/// A lowered descriptor plus the authored element behind each descriptor id,
/// so runtime compile errors can name what the author has to fix.
pub(super) struct LoweredAnimationGraph {
    pub(super) descriptor: AnimationGraphDescriptor,
    pub(super) source_node_by_id: HashMap<AnimationNodeId, NodeId>,
    pub(super) variable_by_parameter: HashMap<AnimationParameterId, VariableId>,
    /// The first montage node, in document order, that names each slot.
    pub(super) source_node_by_slot: HashMap<AnimationSlotId, NodeId>,
}

pub(super) fn lower(graph: &GraphDocument) -> Result<LoweredAnimationGraph, GraphCompileFailure> {
    lower_inner(graph).map_err(|diagnostic| {
        let mut diagnostics = acacia_graph::GraphDiagnostics::new();
        diagnostics.push(*diagnostic);
        GraphCompileFailure {
            message: "Animation Graph lowering failed".to_string(),
            diagnostics,
        }
    })
}

fn lower_inner(graph: &GraphDocument) -> ValueResult<LoweredAnimationGraph> {
    conform(graph)?;
    let skeleton_id = skeleton_id(graph)?;
    let (parameters, parameter_ids) = lower_parameters(graph)?;
    let (slots, slot_by_node) = lower_slots(graph)?;
    let variable_by_parameter = parameter_ids
        .iter()
        .map(|(variable, parameter)| (*parameter, *variable))
        .collect();
    let mut source_node_by_slot = HashMap::new();
    for node in &graph.nodes {
        if let Some(slot) = slot_by_node.get(&node.id) {
            source_node_by_slot.entry(*slot).or_insert(node.id);
        }
    }

    let output_nodes = graph
        .nodes
        .iter()
        .filter(|node| node.kind.key.as_str() == Keys::NODE_OUTPUT)
        .collect::<Vec<_>>();
    let output_node = match output_nodes.as_slice() {
        [] => {
            return Err(Box::new(GraphDiagnostic::error(
                "animation3d.output_missing",
                "Animation Graph requires exactly one output node",
            )));
        }
        [output] => *output,
        outputs => {
            return Err(Box::new(
                GraphDiagnostic::error(
                    "animation3d.output_multiple",
                    "Animation Graph has more than one output node",
                )
                .with_element(GraphElementId::Node(outputs[1].id)),
            ));
        }
    };

    let mut node_ids = HashMap::new();
    let mut source_node_by_id = HashMap::new();
    for (index, node) in graph
        .nodes
        .iter()
        .filter(|node| node.kind.key.as_str() != Keys::NODE_OUTPUT)
        .enumerate()
    {
        let raw_id = u32::try_from(index + 1).map_err(|_| {
            Box::new(GraphDiagnostic::error(
                "animation3d.too_many_nodes",
                "Animation Graph exceeds the descriptor node limit",
            ))
        })?;
        let id = AnimationNodeId(raw_id);
        node_ids.insert(node.id, id);
        source_node_by_id.insert(id, node.id);
    }

    let context = LoweringContext {
        graph,
        node_ids: &node_ids,
        parameter_ids: &parameter_ids,
        slot_by_node: &slot_by_node,
    };
    let mut nodes = Vec::with_capacity(node_ids.len());
    for node in &graph.nodes {
        if let Some(id) = node_ids.get(&node.id) {
            nodes.push(lower_node(node, *id, &context)?);
        }
    }

    let output = context.single_input(output_node, Keys::PORT_OUTPUT_INPUT)?;
    let mut source_nodes = source_node_by_id
        .iter()
        .map(
            |(node, source): (&AnimationNodeId, &NodeId)| AnimationNodeSource {
                node: *node,
                source: source.uuid(),
            },
        )
        .collect::<Vec<_>>();
    source_nodes.sort_by_key(|source| source.node.0);
    Ok(LoweredAnimationGraph {
        descriptor: AnimationGraphDescriptor {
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

fn lower_node(
    node: &GraphNode,
    id: AnimationNodeId,
    context: &LoweringContext<'_>,
) -> ValueResult<AnimationNodeDescriptor> {
    Ok(match node.kind.key.as_str() {
        Keys::NODE_PLAY_CLIP => AnimationNodeDescriptor::Clip {
            id,
            clip: crate::ClipSource {
                clip_id: required_asset(node, Keys::PROPERTY_CLIP)?,
                retarget_map: optional_asset(node, Keys::PROPERTY_RETARGET_MAP)?,
            },
            speed_parameter: optional_parameter(
                node,
                Keys::PROPERTY_SPEED_PARAM,
                context.parameter_ids,
            )?,
        },
        Keys::NODE_REST_POSE => AnimationNodeDescriptor::RestPose { id },
        Keys::NODE_BLEND => AnimationNodeDescriptor::Blend {
            id,
            a: context.single_input(node, Keys::PORT_BLEND_A)?,
            b: context.single_input(node, Keys::PORT_BLEND_B)?,
            alpha_parameter: required_parameter(
                node,
                Keys::PROPERTY_ALPHA_PARAM,
                context.parameter_ids,
            )?,
        },
        Keys::NODE_BLEND_SPACE_1D => AnimationNodeDescriptor::BlendSpace1D {
            id,
            parameter: required_parameter(node, Keys::PROPERTY_PARAM, context.parameter_ids)?,
            entries: complex::blend_entries_1d(node)?,
        },
        Keys::NODE_BLEND_SPACE_2D => AnimationNodeDescriptor::BlendSpace2D {
            id,
            x_parameter: required_parameter(node, Keys::PROPERTY_PARAM_X, context.parameter_ids)?,
            y_parameter: required_parameter(node, Keys::PROPERTY_PARAM_Y, context.parameter_ids)?,
            entries: complex::blend_entries_2d(node)?,
        },
        Keys::NODE_ADDITIVE_BLEND => AnimationNodeDescriptor::AdditiveBlend {
            id,
            base: context.single_input(node, Keys::PORT_ADDITIVE_BLEND_BASE)?,
            additive: context.single_input(node, Keys::PORT_ADDITIVE_BLEND_ADDITIVE)?,
            alpha_parameter: required_parameter(
                node,
                Keys::PROPERTY_ALPHA_PARAM,
                context.parameter_ids,
            )?,
        },
        Keys::NODE_LAYER_BLEND => AnimationNodeDescriptor::LayerBlend {
            id,
            base: context.single_input(node, Keys::PORT_LAYER_BLEND_BASE)?,
            overlay: context.single_input(node, Keys::PORT_LAYER_BLEND_OVERLAY)?,
            mask: bone_mask(node, Keys::PROPERTY_MASK_WEIGHTS)?,
            alpha_parameter: required_parameter(
                node,
                Keys::PROPERTY_ALPHA_PARAM,
                context.parameter_ids,
            )?,
        },
        Keys::NODE_PLAYBACK_CHANNEL => lower_playback_channel(node, id, context)?,
        Keys::NODE_SELECT => AnimationNodeDescriptor::Select {
            id,
            condition_parameter: required_parameter(
                node,
                Keys::PROPERTY_CONDITION_PARAM,
                context.parameter_ids,
            )?,
            branches: context.inputs(node, Keys::PORT_SELECT_BRANCHES)?,
        },
        Keys::NODE_MIRROR => AnimationNodeDescriptor::Mirror {
            id,
            input: context.single_input(node, Keys::PORT_MIRROR_INPUT)?,
            mirror_map_id: required_asset(node, Keys::PROPERTY_MIRROR_MAP)?,
        },
        Keys::NODE_INERTIALIZE => AnimationNodeDescriptor::Inertialize {
            id,
            input: context.single_input(node, Keys::PORT_INERTIALIZE_INPUT)?,
            duration: f32_or(node, Keys::PROPERTY_DURATION, 0.25)?,
        },
        Keys::NODE_IK_TWO_BONE => AnimationNodeDescriptor::IKTwoBone {
            id,
            input: context.single_input(node, Keys::PORT_IK_TWO_BONE_INPUT)?,
            config: AnimationTwoBoneIKDescriptor {
                root_bone: required_u16(node, Keys::PROPERTY_ROOT_BONE)?,
                mid_bone: required_u16(node, Keys::PROPERTY_MID_BONE)?,
                tip_bone: required_u16(node, Keys::PROPERTY_TIP_BONE)?,
                target_parameter: required_parameter(
                    node,
                    Keys::PROPERTY_TARGET_PARAM,
                    context.parameter_ids,
                )?,
                pole_parameter: required_parameter(
                    node,
                    Keys::PROPERTY_POLE_PARAM,
                    context.parameter_ids,
                )?,
                weight_parameter: required_parameter(
                    node,
                    Keys::PROPERTY_BLEND_WEIGHT,
                    context.parameter_ids,
                )?,
            },
        },
        Keys::NODE_IK_CHAIN => lower_ik_chain(node, id, context)?,
        Keys::NODE_LOOK_AT => lower_look_at(node, id, context)?,
        Keys::NODE_FOOT_PLACEMENT => lower_foot_placement(node, id, context)?,
        Keys::NODE_FULL_BODY_IK => lower_full_body_ik(node, id, context)?,
        Keys::NODE_MOTION_MATCH => lower_motion_match(node, id, context)?,
        Keys::NODE_MONTAGE_SLOT => AnimationNodeDescriptor::MontageSlot {
            id,
            slot: context.slot_by_node[&node.id],
            source: context.single_input(node, Keys::PORT_MONTAGE_SLOT_SOURCE)?,
            mask: bone_mask(node, Keys::PROPERTY_MASK_WEIGHTS)?,
        },
        _ => return Err(node_unsupported(node)),
    })
}

fn lower_playback_channel(
    node: &GraphNode,
    id: AnimationNodeId,
    context: &LoweringContext<'_>,
) -> ValueResult<AnimationNodeDescriptor> {
    let mut states = complex::states(node)?;
    let poses = context.inputs(node, Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE)?;
    if states.len() != poses.len() {
        return Err(Box::new(
            GraphDiagnostic::error(
                "animation3d.state_pose_count",
                format!(
                    "playback channel has {} states but {} state pose inputs",
                    states.len(),
                    poses.len()
                ),
            )
            .with_element(GraphElementId::Node(node.id)),
        ));
    }
    for (state, pose) in states.iter_mut().zip(poses) {
        state.pose = pose;
    }
    Ok(AnimationNodeDescriptor::PlaybackChannel { id, states })
}

fn lower_ik_chain(
    node: &GraphNode,
    id: AnimationNodeId,
    context: &LoweringContext<'_>,
) -> ValueResult<AnimationNodeDescriptor> {
    let solver = match string_or(node, Keys::PROPERTY_SOLVER, "FABRIK")?.as_str() {
        "CCD" => ChainIKSolver::CCD,
        "FABRIK" => ChainIKSolver::FABRIK,
        _ => {
            return Err(property_error(
                node,
                Keys::PROPERTY_SOLVER,
                "expected CCD or FABRIK",
            ));
        }
    };
    Ok(AnimationNodeDescriptor::IKChain {
        id,
        input: context.single_input(node, Keys::PORT_IK_CHAIN_INPUT)?,
        config: AnimationChainIKDescriptor {
            bone_chain: u16_list(node, Keys::PROPERTY_BONE_CHAIN)?,
            target_parameter: required_parameter(
                node,
                Keys::PROPERTY_TARGET_PARAM,
                context.parameter_ids,
            )?,
            pole_parameter: context.optional_vec3_parameter(node, Keys::PROPERTY_POLE_PARAM)?,
            weight_parameter: required_parameter(
                node,
                Keys::PROPERTY_BLEND_WEIGHT,
                context.parameter_ids,
            )?,
            max_iterations: u8_or(node, Keys::PROPERTY_MAX_ITERATIONS, 10)?,
            convergence_threshold: f32_or(node, Keys::PROPERTY_CONVERGENCE_THRESHOLD, 0.001)?,
            soft_reach: f32_or(node, Keys::PROPERTY_SOFT_REACH, 0.0)?,
            solver,
        },
    })
}

fn lower_look_at(
    node: &GraphNode,
    id: AnimationNodeId,
    context: &LoweringContext<'_>,
) -> ValueResult<AnimationNodeDescriptor> {
    let bone_chain = u16_list(node, Keys::PROPERTY_BONE_CHAIN)?;
    let mut chain_weights = f32_list(node, Keys::PROPERTY_CHAIN_WEIGHTS)?;
    if chain_weights.is_empty() && !bone_chain.is_empty() {
        chain_weights.resize(bone_chain.len(), 1.0);
    }
    Ok(AnimationNodeDescriptor::LookAt {
        id,
        input: context.single_input(node, Keys::PORT_LOOK_AT_INPUT)?,
        config: AnimationLookAtDescriptor {
            bone_chain,
            chain_weights,
            target_parameter: required_parameter(
                node,
                Keys::PROPERTY_TARGET_PARAM,
                context.parameter_ids,
            )?,
            clamp_horizontal: f32_or(node, Keys::PROPERTY_CLAMP_HORIZONTAL, 90.0)?,
            clamp_vertical: f32_or(node, Keys::PROPERTY_CLAMP_VERTICAL, 60.0)?,
            speed: f32_or(node, Keys::PROPERTY_SPEED, 10.0)?,
        },
    })
}

fn lower_foot_placement(
    node: &GraphNode,
    id: AnimationNodeId,
    context: &LoweringContext<'_>,
) -> ValueResult<AnimationNodeDescriptor> {
    Ok(AnimationNodeDescriptor::FootPlacement {
        id,
        input: context.single_input(node, Keys::PORT_FOOT_PLACEMENT_INPUT)?,
        config: FootPlacementConfig {
            left_foot_bone: required_u16(node, Keys::PROPERTY_LEFT_FOOT_BONE)?,
            right_foot_bone: required_u16(node, Keys::PROPERTY_RIGHT_FOOT_BONE)?,
            left_ik_chain: required_u16_3(node, Keys::PROPERTY_LEFT_IK_CHAIN)?,
            right_ik_chain: required_u16_3(node, Keys::PROPERTY_RIGHT_IK_CHAIN)?,
            hip_bone: required_u16(node, Keys::PROPERTY_HIP_BONE)?,
            raycast_height: f32_or(node, Keys::PROPERTY_RAYCAST_HEIGHT, 1.5)?,
            raycast_distance: f32_or(node, Keys::PROPERTY_RAYCAST_DISTANCE, 2.0)?,
            foot_offset: f32_or(node, Keys::PROPERTY_FOOT_OFFSET, 0.05)?,
            hip_adjustment_speed: f32_or(node, Keys::PROPERTY_HIP_ADJUSTMENT_SPEED, 5.0)?,
            max_correction: f32_or(node, Keys::PROPERTY_MAX_CORRECTION, 0.5)?,
        },
    })
}

fn lower_full_body_ik(
    node: &GraphNode,
    id: AnimationNodeId,
    context: &LoweringContext<'_>,
) -> ValueResult<AnimationNodeDescriptor> {
    let root_behavior = match string_or(node, Keys::PROPERTY_ROOT_BEHAVIOR, "PrePull")?.as_str() {
        "PrePull" => FBIKRootBehavior::PrePull,
        "Pinned" => FBIKRootBehavior::Pinned,
        "Free" => FBIKRootBehavior::Free,
        _ => {
            return Err(property_error(
                node,
                Keys::PROPERTY_ROOT_BEHAVIOR,
                "expected PrePull, Pinned, or Free",
            ));
        }
    };
    Ok(AnimationNodeDescriptor::FullBodyIK {
        id,
        input: context.single_input(node, Keys::PORT_FULL_BODY_IK_INPUT)?,
        effectors: complex::effectors(node, context.parameter_ids)?,
        bone_settings: complex::bone_settings(node)?,
        solver: FBIKSolverSettings {
            iterations: u8_or(node, Keys::PROPERTY_ITERATIONS, 8)?,
            mass_multiplier: f32_or(node, Keys::PROPERTY_MASS_MULTIPLIER, 1.0)?,
            allow_stretch: bool_or(node, Keys::PROPERTY_ALLOW_STRETCH, false)?,
            max_angle: f32_or(node, Keys::PROPERTY_MAX_ANGLE, 45.0)?,
            over_relaxation: f32_or(node, Keys::PROPERTY_OVER_RELAXATION, 1.3)?,
            root_behavior,
        },
    })
}

fn lower_motion_match(
    node: &GraphNode,
    id: AnimationNodeId,
    context: &LoweringContext<'_>,
) -> ValueResult<AnimationNodeDescriptor> {
    let steering_half_life = f32_or(
        node,
        Keys::PROPERTY_STEERING_HALF_LIFE,
        DEFAULT_STEERING_HALF_LIFE,
    )?;
    if steering_half_life <= 0.0 {
        return Err(property_error(
            node,
            Keys::PROPERTY_STEERING_HALF_LIFE,
            "half-life must be positive",
        ));
    }
    Ok(AnimationNodeDescriptor::MotionMatch {
        id,
        database_id: required_asset(node, Keys::PROPERTY_DATABASE)?,
        config: AnimationMotionMatchDescriptor {
            pose_weight: f32_or(node, Keys::PROPERTY_POSE_WEIGHT, 1.0)?,
            trajectory_weight: f32_or(node, Keys::PROPERTY_TRAJECTORY_WEIGHT, 1.0)?,
            query_rate: u8_or(node, Keys::PROPERTY_QUERY_RATE, 1)?,
            inertialize_duration: f32_or(node, Keys::PROPERTY_INERTIALIZE_DURATION, 0.15)?,
            change_threshold: f32_or(node, Keys::PROPERTY_CHANGE_THRESHOLD, 0.1)?,
            async_queries: bool_or(node, Keys::PROPERTY_ASYNC_QUERIES, false)?,
            desired_velocity_parameter: context
                .optional_vec3_parameter(node, Keys::PROPERTY_DESIRED_VELOCITY_PARAM)?,
            desired_facing_parameter: context
                .optional_vec3_parameter(node, Keys::PROPERTY_DESIRED_FACING_PARAM)?,
            steering_half_life,
        },
    })
}

struct LoweringContext<'a> {
    graph: &'a GraphDocument,
    node_ids: &'a HashMap<NodeId, AnimationNodeId>,
    parameter_ids: &'a HashMap<VariableId, AnimationParameterId>,
    slot_by_node: &'a HashMap<NodeId, AnimationSlotId>,
}

impl LoweringContext<'_> {
    /// An optional reference to a Vec3 variable. The kind is checked here, not
    /// only by the descriptor compiler, so the error names the property.
    fn optional_vec3_parameter(
        &self,
        node: &GraphNode,
        key: &str,
    ) -> ValueResult<Option<AnimationParameterId>> {
        let parameter = optional_parameter(node, key, self.parameter_ids)?;
        if let Some(GraphValue::Variable(variable)) = property(node, key) {
            let is_vec3 = self.graph.variables.iter().any(|candidate| {
                candidate.id == *variable && candidate.data_type.key.as_str() == Keys::TYPE_VEC3
            });
            if !is_vec3 {
                return Err(property_error(node, key, "expected a Vec3 variable"));
            }
        }
        Ok(parameter)
    }

    fn single_input(&self, node: &GraphNode, port: &str) -> ValueResult<AnimationNodeId> {
        let inputs = self.input_edges(node, port)?;
        match inputs.as_slice() {
            [] => Err(Box::new(
                GraphDiagnostic::error(
                    "animation3d.input_missing",
                    format!("node input '{port}' is not connected"),
                )
                .with_element(GraphElementId::Node(node.id)),
            )),
            [(_, input)] => Ok(*input),
            many => Err(Box::new(
                GraphDiagnostic::error(
                    "animation3d.input_multiple",
                    format!("node input '{port}' has more than one connection"),
                )
                .with_element(GraphElementId::Edge(many[1].0.id)),
            )),
        }
    }

    fn inputs(&self, node: &GraphNode, port: &str) -> ValueResult<Vec<AnimationNodeId>> {
        Ok(self
            .input_edges(node, port)?
            .into_iter()
            .map(|(_, id)| id)
            .collect())
    }

    fn input_edges<'a>(
        &'a self,
        node: &GraphNode,
        port: &str,
    ) -> ValueResult<Vec<(&'a GraphEdge, AnimationNodeId)>> {
        let mut edges = self
            .graph
            .edges
            .iter()
            .enumerate()
            .filter_map(|(index, edge)| {
                if edge.to.node != node.id {
                    return None;
                }
                let target_port = edge.to.port?;
                let definition = node
                    .ports
                    .iter()
                    .find(|candidate| candidate.id == target_port)?
                    .definition
                    .key
                    .as_str();
                (definition == port).then_some((index, edge))
            })
            .collect::<Vec<_>>();
        edges.sort_by_key(|(index, edge)| (edge.order.unwrap_or(i32::MAX), *index));

        edges
            .into_iter()
            .map(|(_, edge)| {
                let source = self.node_ids.get(&edge.from.node).copied().ok_or_else(|| {
                    Box::new(
                        GraphDiagnostic::error(
                            "animation3d.input_source",
                            "pose input must originate from an animation node",
                        )
                        .with_element(GraphElementId::Edge(edge.id)),
                    )
                })?;
                Ok((edge, source))
            })
            .collect()
    }
}
