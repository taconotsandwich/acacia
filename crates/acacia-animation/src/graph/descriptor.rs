use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::graph::node::*;
use crate::graph::parameter::ParameterLayout;
use crate::pose::BoneMask;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnimationParameterId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnimationNodeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnimationSlotId(pub u32);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnimationParameterDefault {
    Float(f32),
    Bool(bool),
    Int(i32),
    Trigger,
    Vec3(Vec3),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationParameterDescriptor {
    pub id: AnimationParameterId,
    pub name: String,
    pub default_value: AnimationParameterDefault,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationSlotDescriptor {
    pub id: AnimationSlotId,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimationGraphDescriptor {
    pub skeleton_id: AssetId,
    pub parameters: Vec<AnimationParameterDescriptor>,
    pub slots: Vec<AnimationSlotDescriptor>,
    pub nodes: Vec<AnimationNodeDescriptor>,
    pub output: AnimationNodeId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AnimationNodeDescriptor {
    Clip {
        id: AnimationNodeId,
        clip_id: AssetId,
        speed_parameter: Option<AnimationParameterId>,
    },
    Blend {
        id: AnimationNodeId,
        a: AnimationNodeId,
        b: AnimationNodeId,
        alpha_parameter: AnimationParameterId,
    },
    BlendSpace1D {
        id: AnimationNodeId,
        parameter: AnimationParameterId,
        entries: Vec<AnimationBlendSpace1DEntry>,
    },
    BlendSpace2D {
        id: AnimationNodeId,
        x_parameter: AnimationParameterId,
        y_parameter: AnimationParameterId,
        entries: Vec<AnimationBlendSpace2DEntry>,
    },
    AdditiveBlend {
        id: AnimationNodeId,
        base: AnimationNodeId,
        additive: AnimationNodeId,
        alpha_parameter: AnimationParameterId,
    },
    LayerBlend {
        id: AnimationNodeId,
        base: AnimationNodeId,
        overlay: AnimationNodeId,
        mask: Option<BoneMask>,
        alpha_parameter: AnimationParameterId,
    },
    StateMachine {
        id: AnimationNodeId,
        states: Vec<AnimationStateDescriptor>,
        transitions: Vec<AnimationTransitionDescriptor>,
    },
    Select {
        id: AnimationNodeId,
        condition_parameter: AnimationParameterId,
        branches: Vec<AnimationNodeId>,
    },
    Mirror {
        id: AnimationNodeId,
        input: AnimationNodeId,
        mirror_map_id: AssetId,
    },
    Inertialize {
        id: AnimationNodeId,
        input: AnimationNodeId,
        duration: f32,
    },
    IKTwoBone {
        id: AnimationNodeId,
        input: AnimationNodeId,
        config: AnimationTwoBoneIKDescriptor,
    },
    IKChain {
        id: AnimationNodeId,
        input: AnimationNodeId,
        config: AnimationChainIKDescriptor,
    },
    LookAt {
        id: AnimationNodeId,
        input: AnimationNodeId,
        config: AnimationLookAtDescriptor,
    },
    FootPlacement {
        id: AnimationNodeId,
        input: AnimationNodeId,
        config: FootPlacementConfig,
    },
    FullBodyIK {
        id: AnimationNodeId,
        input: AnimationNodeId,
        effectors: Vec<AnimationFBIKEffectorDescriptor>,
        bone_settings: Vec<FBIKBoneSetting>,
        solver: FBIKSolverSettings,
    },
    MotionMatch {
        id: AnimationNodeId,
        database_id: AssetId,
        config: MotionMatchConfig,
    },
    MontageSlot {
        id: AnimationNodeId,
        slot: AnimationSlotId,
        source: AnimationNodeId,
        mask: Option<BoneMask>,
    },
}

impl AnimationNodeDescriptor {
    pub fn id(&self) -> AnimationNodeId {
        match self {
            Self::Clip { id, .. }
            | Self::Blend { id, .. }
            | Self::BlendSpace1D { id, .. }
            | Self::BlendSpace2D { id, .. }
            | Self::AdditiveBlend { id, .. }
            | Self::LayerBlend { id, .. }
            | Self::StateMachine { id, .. }
            | Self::Select { id, .. }
            | Self::Mirror { id, .. }
            | Self::Inertialize { id, .. }
            | Self::IKTwoBone { id, .. }
            | Self::IKChain { id, .. }
            | Self::LookAt { id, .. }
            | Self::FootPlacement { id, .. }
            | Self::FullBodyIK { id, .. }
            | Self::MotionMatch { id, .. }
            | Self::MontageSlot { id, .. } => *id,
        }
    }

    fn kind_name(&self) -> &'static str {
        match self {
            Self::Clip { .. } => "Clip",
            Self::Blend { .. } => "Blend",
            Self::BlendSpace1D { .. } => "BlendSpace1D",
            Self::BlendSpace2D { .. } => "BlendSpace2D",
            Self::AdditiveBlend { .. } => "AdditiveBlend",
            Self::LayerBlend { .. } => "LayerBlend",
            Self::StateMachine { .. } => "StateMachine",
            Self::Select { .. } => "Select",
            Self::Mirror { .. } => "Mirror",
            Self::Inertialize { .. } => "Inertialize",
            Self::IKTwoBone { .. } => "IKTwoBone",
            Self::IKChain { .. } => "IKChain",
            Self::LookAt { .. } => "LookAt",
            Self::FootPlacement { .. } => "FootPlacement",
            Self::FullBodyIK { .. } => "FullBodyIK",
            Self::MotionMatch { .. } => "MotionMatch",
            Self::MontageSlot { .. } => "MontageSlot",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationBlendSpace1DEntry {
    pub position: f32,
    pub clip_id: AssetId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationBlendSpace2DEntry {
    pub position: [f32; 2],
    pub clip_id: AssetId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationStateDescriptor {
    pub name: String,
    pub pose: AnimationNodeId,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationTransitionDescriptor {
    pub source: AnimationTransitionSourceDescriptor,
    pub target: String,
    pub condition: AnimationConditionDescriptor,
    pub duration: f32,
    pub priority: i16,
    pub interruptible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimationTransitionSourceDescriptor {
    State(String),
    Any,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnimationConditionDescriptor {
    Bool {
        parameter: AnimationParameterId,
        expected: bool,
    },
    Float {
        parameter: AnimationParameterId,
        op: AnimationCompareOp,
        threshold: f32,
    },
    Int {
        parameter: AnimationParameterId,
        op: AnimationCompareOp,
        threshold: i32,
    },
    Trigger {
        parameter: AnimationParameterId,
    },
    ClipEnded,
    And(Vec<AnimationConditionDescriptor>),
    Or(Vec<AnimationConditionDescriptor>),
    Not(Box<AnimationConditionDescriptor>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimationCompareOp {
    Greater,
    Less,
    GreaterOrEqual,
    LessOrEqual,
    Equal,
    NotEqual,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationTwoBoneIKDescriptor {
    pub root_bone: u16,
    pub mid_bone: u16,
    pub tip_bone: u16,
    pub target_parameter: AnimationParameterId,
    pub pole_parameter: AnimationParameterId,
    pub weight_parameter: AnimationParameterId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationChainIKDescriptor {
    pub bone_chain: Vec<u16>,
    pub target_parameter: AnimationParameterId,
    pub pole_parameter: Option<AnimationParameterId>,
    pub weight_parameter: AnimationParameterId,
    pub max_iterations: u8,
    pub convergence_threshold: f32,
    pub solver: ChainIKSolver,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationLookAtDescriptor {
    pub bone_chain: Vec<u16>,
    pub chain_weights: Vec<f32>,
    pub target_parameter: AnimationParameterId,
    pub clamp_horizontal: f32,
    pub clamp_vertical: f32,
    pub speed: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationFBIKEffectorDescriptor {
    pub bone_index: u16,
    pub target_position_parameter: AnimationParameterId,
    pub target_rotation_parameter: AnimationParameterId,
    pub position_alpha: f32,
    pub rotation_alpha: f32,
    pub strength: f32,
    pub chain_depth: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterKind {
    Float,
    Bool,
    Int,
    Trigger,
    Vec3,
}

#[derive(Debug, Clone, Copy)]
struct ParameterBinding {
    kind: ParameterKind,
    index: u16,
}

#[derive(Debug, Error)]
pub enum DescriptorCompileError {
    #[error("empty graph descriptor")]
    EmptyGraph,
    #[error("empty graph output")]
    EmptyOutput,
    #[error("duplicate animation node id {0}")]
    DuplicateNodeId(u32),
    #[error("duplicate animation parameter id {0}")]
    DuplicateParameterId(u32),
    #[error("duplicate animation parameter name '{0}'")]
    DuplicateParameterName(String),
    #[error("duplicate animation slot id {0}")]
    DuplicateSlotId(u32),
    #[error("duplicate animation slot name '{0}'")]
    DuplicateSlotName(String),
    #[error("unknown animation node id {0}")]
    UnknownNodeId(u32),
    #[error("unknown animation parameter id {0}")]
    UnknownParameterId(u32),
    #[error("unknown animation slot id {0}")]
    UnknownSlotId(u32),
    #[error("animation parameter {id} has kind {actual:?}, expected {expected:?}")]
    ParameterKindMismatch {
        id: u32,
        expected: ParameterKind,
        actual: ParameterKind,
    },
    #[error("cycle detected in animation graph descriptor")]
    CycleDetected,
    #[error("node {node} has invalid input: {reason}")]
    InvalidNodeInput { node: u32, reason: String },
    #[error("state machine node {node} has invalid state '{state}'")]
    InvalidState { node: u32, state: String },
}

pub fn compile_descriptor(
    descriptor: &AnimationGraphDescriptor,
) -> Result<CompiledAnimationGraph, DescriptorCompileError> {
    if descriptor.nodes.is_empty() {
        return Err(DescriptorCompileError::EmptyGraph);
    }
    if descriptor.output.0 == 0 {
        return Err(DescriptorCompileError::EmptyOutput);
    }

    let (parameter_layout, parameter_bindings) = build_parameter_layout(&descriptor.parameters)?;
    let slots = build_slots(&descriptor.slots)?;
    let node_by_id = build_node_map(&descriptor.nodes)?;
    if !node_by_id.contains_key(&descriptor.output) {
        return Err(DescriptorCompileError::UnknownNodeId(descriptor.output.0));
    }

    let sorted_ids = topological_sort(&descriptor.nodes, &node_by_id)?;
    let mut slot_by_node: HashMap<AnimationNodeId, u8> = HashMap::new();
    let mut node_index_by_id: HashMap<AnimationNodeId, u16> = HashMap::new();
    let mut state_offset = 0u32;
    let mut clip_references = Vec::new();
    let mut nodes = Vec::with_capacity(sorted_ids.len() + 1);
    let mut metadata = Vec::with_capacity(sorted_ids.len() + 1);

    for node_id in sorted_ids {
        let source = node_by_id[&node_id];
        let out = slot_by_node.len() as u8;
        let node_index = nodes.len() as u16;
        slot_by_node.insert(node_id, out);
        node_index_by_id.insert(node_id, node_index);

        nodes.push(emit_node(
            source,
            out,
            &slot_by_node,
            &node_index_by_id,
            &slots,
            &parameter_bindings,
            &mut state_offset,
            &mut clip_references,
        )?);
        metadata.push(StateDebugInfo {
            node_name: format!("{}_{}", source.kind_name(), source.id().0),
            editor_position: [0.0, 0.0],
            node_type: source.kind_name().to_string(),
        });
    }

    let output_slot = *slot_by_node
        .get(&descriptor.output)
        .ok_or(DescriptorCompileError::UnknownNodeId(descriptor.output.0))?;
    nodes.push(GraphNode::Output { input: output_slot });
    metadata.push(StateDebugInfo {
        node_name: "Output".to_string(),
        editor_position: [0.0, 0.0],
        node_type: "Output".to_string(),
    });

    Ok(CompiledAnimationGraph {
        nodes,
        parameter_layout,
        clip_references,
        max_concurrent_poses: slot_by_node.len() as u8,
        state_size: state_offset,
        state_metadata: metadata,
    })
}

fn build_parameter_layout(
    parameters: &[AnimationParameterDescriptor],
) -> Result<
    (
        ParameterLayout,
        HashMap<AnimationParameterId, ParameterBinding>,
    ),
    DescriptorCompileError,
> {
    let mut layout = ParameterLayout::default();
    let mut bindings = HashMap::new();
    let mut names = HashSet::new();

    for parameter in parameters {
        if parameter.id.0 == 0 || bindings.contains_key(&parameter.id) {
            return Err(DescriptorCompileError::DuplicateParameterId(parameter.id.0));
        }
        if parameter.name.trim().is_empty() || !names.insert(parameter.name.clone()) {
            return Err(DescriptorCompileError::DuplicateParameterName(
                parameter.name.clone(),
            ));
        }

        let binding = match parameter.default_value {
            AnimationParameterDefault::Float(_) => {
                let index = layout.float_names.len() as u16;
                layout.float_names.insert(parameter.name.clone(), index);
                ParameterBinding {
                    kind: ParameterKind::Float,
                    index,
                }
            }
            AnimationParameterDefault::Bool(_) => {
                let index = layout.bool_names.len() as u16;
                layout.bool_names.insert(parameter.name.clone(), index);
                ParameterBinding {
                    kind: ParameterKind::Bool,
                    index,
                }
            }
            AnimationParameterDefault::Int(_) => {
                let index = layout.int_names.len() as u16;
                layout.int_names.insert(parameter.name.clone(), index);
                ParameterBinding {
                    kind: ParameterKind::Int,
                    index,
                }
            }
            AnimationParameterDefault::Trigger => {
                let index = layout.trigger_names.len() as u16;
                layout.trigger_names.insert(parameter.name.clone(), index);
                ParameterBinding {
                    kind: ParameterKind::Trigger,
                    index,
                }
            }
            AnimationParameterDefault::Vec3(_) => {
                let index = layout.vec3_names.len() as u16;
                layout.vec3_names.insert(parameter.name.clone(), index);
                ParameterBinding {
                    kind: ParameterKind::Vec3,
                    index,
                }
            }
        };
        bindings.insert(parameter.id, binding);
    }

    Ok((layout, bindings))
}

fn build_slots(
    slots: &[AnimationSlotDescriptor],
) -> Result<HashMap<AnimationSlotId, String>, DescriptorCompileError> {
    let mut ids = HashMap::new();
    let mut names = HashSet::new();
    for slot in slots {
        if slot.id.0 == 0 || ids.contains_key(&slot.id) {
            return Err(DescriptorCompileError::DuplicateSlotId(slot.id.0));
        }
        if slot.name.trim().is_empty() || !names.insert(slot.name.clone()) {
            return Err(DescriptorCompileError::DuplicateSlotName(slot.name.clone()));
        }
        ids.insert(slot.id, slot.name.clone());
    }
    Ok(ids)
}

fn build_node_map(
    nodes: &[AnimationNodeDescriptor],
) -> Result<HashMap<AnimationNodeId, &AnimationNodeDescriptor>, DescriptorCompileError> {
    let mut map = HashMap::new();
    for node in nodes {
        let id = node.id();
        if id.0 == 0 || map.insert(id, node).is_some() {
            return Err(DescriptorCompileError::DuplicateNodeId(id.0));
        }
    }
    Ok(map)
}

fn topological_sort(
    nodes: &[AnimationNodeDescriptor],
    node_by_id: &HashMap<AnimationNodeId, &AnimationNodeDescriptor>,
) -> Result<Vec<AnimationNodeId>, DescriptorCompileError> {
    let mut dependency_count: HashMap<AnimationNodeId, usize> = HashMap::new();
    let mut dependents: HashMap<AnimationNodeId, Vec<AnimationNodeId>> = HashMap::new();

    for node in nodes {
        let id = node.id();
        let dependencies = node_dependencies(node);
        for dep in &dependencies {
            if !node_by_id.contains_key(dep) {
                return Err(DescriptorCompileError::UnknownNodeId(dep.0));
            }
            dependents.entry(*dep).or_default().push(id);
        }
        dependency_count.insert(id, dependencies.len());
    }

    let mut ready: Vec<_> = dependency_count
        .iter()
        .filter_map(|(id, count)| (*count == 0).then_some(*id))
        .collect();
    ready.sort_by_key(|id| id.0);

    let mut sorted = Vec::with_capacity(nodes.len());
    while !ready.is_empty() {
        let id = ready.remove(0);
        sorted.push(id);
        if let Some(children) = dependents.get(&id) {
            for child in children {
                let count = dependency_count
                    .get_mut(child)
                    .expect("known dependent node");
                *count -= 1;
                if *count == 0 {
                    ready.push(*child);
                    ready.sort_by_key(|id| id.0);
                }
            }
        }
    }

    if sorted.len() != nodes.len() {
        return Err(DescriptorCompileError::CycleDetected);
    }
    Ok(sorted)
}

fn node_dependencies(node: &AnimationNodeDescriptor) -> Vec<AnimationNodeId> {
    match node {
        AnimationNodeDescriptor::Clip { .. } | AnimationNodeDescriptor::MotionMatch { .. } => {
            Vec::new()
        }
        AnimationNodeDescriptor::Blend { a, b, .. } => vec![*a, *b],
        AnimationNodeDescriptor::BlendSpace1D { .. }
        | AnimationNodeDescriptor::BlendSpace2D { .. } => Vec::new(),
        AnimationNodeDescriptor::AdditiveBlend { base, additive, .. } => vec![*base, *additive],
        AnimationNodeDescriptor::LayerBlend { base, overlay, .. } => vec![*base, *overlay],
        AnimationNodeDescriptor::StateMachine { states, .. } => {
            states.iter().map(|state| state.pose).collect()
        }
        AnimationNodeDescriptor::Select { branches, .. } => branches.clone(),
        AnimationNodeDescriptor::Mirror { input, .. }
        | AnimationNodeDescriptor::Inertialize { input, .. }
        | AnimationNodeDescriptor::IKTwoBone { input, .. }
        | AnimationNodeDescriptor::IKChain { input, .. }
        | AnimationNodeDescriptor::LookAt { input, .. }
        | AnimationNodeDescriptor::FootPlacement { input, .. }
        | AnimationNodeDescriptor::FullBodyIK { input, .. } => vec![*input],
        AnimationNodeDescriptor::MontageSlot { source, .. } => vec![*source],
    }
}

fn emit_node(
    node: &AnimationNodeDescriptor,
    out: u8,
    slot_by_node: &HashMap<AnimationNodeId, u8>,
    node_index_by_id: &HashMap<AnimationNodeId, u16>,
    slots: &HashMap<AnimationSlotId, String>,
    parameters: &HashMap<AnimationParameterId, ParameterBinding>,
    state_offset: &mut u32,
    clip_references: &mut Vec<AssetId>,
) -> Result<GraphNode, DescriptorCompileError> {
    match node {
        AnimationNodeDescriptor::Clip {
            clip_id,
            speed_parameter,
            ..
        } => {
            push_unique_asset(clip_references, *clip_id);
            let cursor_offset = alloc_state(state_offset, 4);
            Ok(GraphNode::SampleClip {
                clip_id: *clip_id,
                cursor_offset,
                speed_param: speed_parameter
                    .map(|id| resolve_parameter(parameters, id, ParameterKind::Float))
                    .transpose()?,
                out,
            })
        }
        AnimationNodeDescriptor::Blend {
            a,
            b,
            alpha_parameter,
            ..
        } => Ok(GraphNode::Blend {
            a: node_slot(slot_by_node, *a)?,
            b: node_slot(slot_by_node, *b)?,
            alpha_param: resolve_parameter(parameters, *alpha_parameter, ParameterKind::Float)?,
            out,
        }),
        AnimationNodeDescriptor::BlendSpace1D {
            parameter, entries, ..
        } => {
            let mut compiled_entries = Vec::with_capacity(entries.len());
            for entry in entries {
                push_unique_asset(clip_references, entry.clip_id);
                compiled_entries.push(BlendEntry1D {
                    position: entry.position,
                    clip_id: entry.clip_id,
                    cursor_offset: alloc_state(state_offset, 4),
                });
            }
            Ok(GraphNode::BlendSpace1D {
                entries: compiled_entries,
                param: resolve_parameter(parameters, *parameter, ParameterKind::Float)?,
                sync: None,
                out,
            })
        }
        AnimationNodeDescriptor::BlendSpace2D {
            x_parameter,
            y_parameter,
            entries,
            ..
        } => {
            let mut compiled_entries = Vec::with_capacity(entries.len());
            for entry in entries {
                push_unique_asset(clip_references, entry.clip_id);
                compiled_entries.push(BlendEntry2D {
                    position: entry.position,
                    clip_id: entry.clip_id,
                    cursor_offset: alloc_state(state_offset, 4),
                });
            }
            Ok(GraphNode::BlendSpace2D {
                entries: compiled_entries,
                param_x: resolve_parameter(parameters, *x_parameter, ParameterKind::Float)?,
                param_y: resolve_parameter(parameters, *y_parameter, ParameterKind::Float)?,
                sync: None,
                out,
            })
        }
        AnimationNodeDescriptor::AdditiveBlend {
            base,
            additive,
            alpha_parameter,
            ..
        } => Ok(GraphNode::AdditiveBlend {
            base: node_slot(slot_by_node, *base)?,
            additive: node_slot(slot_by_node, *additive)?,
            alpha_param: resolve_parameter(parameters, *alpha_parameter, ParameterKind::Float)?,
            out,
        }),
        AnimationNodeDescriptor::LayerBlend {
            base,
            overlay,
            mask,
            alpha_parameter,
            ..
        } => Ok(GraphNode::LayerBlend {
            base: node_slot(slot_by_node, *base)?,
            overlay: node_slot(slot_by_node, *overlay)?,
            mask: mask.clone(),
            alpha_param: resolve_parameter(parameters, *alpha_parameter, ParameterKind::Float)?,
            out,
        }),
        AnimationNodeDescriptor::StateMachine {
            id,
            states,
            transitions,
        } => {
            let compiled_states = compile_states(*id, states, node_index_by_id)?;
            let compiled_transitions =
                compile_transitions(*id, transitions, &compiled_states, parameters)?;
            Ok(GraphNode::StateMachine {
                states: compiled_states,
                transitions: compiled_transitions,
                state_offset: alloc_state(state_offset, STATE_MACHINE_STATE_BYTES),
                out,
            })
        }
        AnimationNodeDescriptor::Select {
            condition_parameter,
            branches,
            ..
        } => Ok(GraphNode::Select {
            condition_param: resolve_parameter(
                parameters,
                *condition_parameter,
                ParameterKind::Int,
            )?,
            branches: branches
                .iter()
                .map(|branch| node_slot(slot_by_node, *branch))
                .collect::<Result<_, _>>()?,
            out,
        }),
        AnimationNodeDescriptor::Mirror {
            input,
            mirror_map_id,
            ..
        } => Ok(GraphNode::Mirror {
            input: node_slot(slot_by_node, *input)?,
            mirror_map_id: *mirror_map_id,
            out,
        }),
        AnimationNodeDescriptor::Inertialize {
            input, duration, ..
        } => Ok(GraphNode::Inertialize {
            input: node_slot(slot_by_node, *input)?,
            duration: *duration,
            state_offset: alloc_state(state_offset, 64),
            out,
        }),
        AnimationNodeDescriptor::IKTwoBone { input, config, .. } => Ok(GraphNode::IKTwoBone {
            input: node_slot(slot_by_node, *input)?,
            config: TwoBoneIKConfig {
                root_bone: config.root_bone,
                mid_bone: config.mid_bone,
                tip_bone: config.tip_bone,
                target_param: resolve_parameter(
                    parameters,
                    config.target_parameter,
                    ParameterKind::Vec3,
                )?,
                pole_param: resolve_parameter(
                    parameters,
                    config.pole_parameter,
                    ParameterKind::Vec3,
                )?,
                blend_weight: resolve_parameter(
                    parameters,
                    config.weight_parameter,
                    ParameterKind::Float,
                )?,
            },
            out,
        }),
        AnimationNodeDescriptor::IKChain { input, config, .. } => Ok(GraphNode::IKChain {
            input: node_slot(slot_by_node, *input)?,
            config: ChainIKConfig {
                bone_chain: config.bone_chain.clone(),
                target_param: resolve_parameter(
                    parameters,
                    config.target_parameter,
                    ParameterKind::Vec3,
                )?,
                pole_param: config
                    .pole_parameter
                    .map(|id| resolve_parameter(parameters, id, ParameterKind::Vec3))
                    .transpose()?,
                blend_weight: resolve_parameter(
                    parameters,
                    config.weight_parameter,
                    ParameterKind::Float,
                )?,
                max_iterations: config.max_iterations,
                convergence_threshold: config.convergence_threshold,
                solver: config.solver,
            },
            out,
        }),
        AnimationNodeDescriptor::LookAt { input, config, .. } => Ok(GraphNode::LookAt {
            input: node_slot(slot_by_node, *input)?,
            config: LookAtConfig {
                bone_chain: config.bone_chain.clone(),
                chain_weights: config.chain_weights.clone(),
                target_param: resolve_parameter(
                    parameters,
                    config.target_parameter,
                    ParameterKind::Vec3,
                )?,
                clamp_horizontal: config.clamp_horizontal,
                clamp_vertical: config.clamp_vertical,
                speed: config.speed,
            },
            out,
        }),
        AnimationNodeDescriptor::FootPlacement { input, config, .. } => {
            Ok(GraphNode::FootPlacement {
                input: node_slot(slot_by_node, *input)?,
                config: config.clone(),
                state_offset: alloc_state(state_offset, 32),
                out,
            })
        }
        AnimationNodeDescriptor::FullBodyIK {
            input,
            effectors,
            bone_settings,
            solver,
            ..
        } => Ok(GraphNode::FullBodyIK {
            input: node_slot(slot_by_node, *input)?,
            config: FullBodyIKConfig {
                effectors: effectors
                    .iter()
                    .map(|effector| {
                        Ok(FBIKEffector {
                            bone_index: effector.bone_index,
                            target_position_param: resolve_parameter(
                                parameters,
                                effector.target_position_parameter,
                                ParameterKind::Vec3,
                            )?,
                            target_rotation_param: resolve_parameter(
                                parameters,
                                effector.target_rotation_parameter,
                                ParameterKind::Vec3,
                            )?,
                            position_alpha: effector.position_alpha,
                            rotation_alpha: effector.rotation_alpha,
                            strength: effector.strength,
                            chain_depth: effector.chain_depth,
                        })
                    })
                    .collect::<Result<_, DescriptorCompileError>>()?,
                bone_settings: bone_settings.clone(),
                solver: solver.clone(),
            },
            out,
        }),
        AnimationNodeDescriptor::MotionMatch {
            database_id,
            config,
            ..
        } => Ok(GraphNode::MotionMatch {
            db_id: *database_id,
            config: config.clone(),
            state_offset: alloc_state(state_offset, 16),
            out,
        }),
        AnimationNodeDescriptor::MontageSlot {
            slot, source, mask, ..
        } => Ok(GraphNode::MontageSlot {
            slot_name: slots
                .get(slot)
                .ok_or(DescriptorCompileError::UnknownSlotId(slot.0))?
                .clone(),
            source: node_slot(slot_by_node, *source)?,
            out,
            mask: mask.clone(),
        }),
    }
}

fn compile_states(
    node_id: AnimationNodeId,
    states: &[AnimationStateDescriptor],
    node_index_by_id: &HashMap<AnimationNodeId, u16>,
) -> Result<Vec<State>, DescriptorCompileError> {
    if states.is_empty() {
        return Err(DescriptorCompileError::InvalidNodeInput {
            node: node_id.0,
            reason: "state machine requires at least one state".to_string(),
        });
    }

    let mut names = HashSet::new();
    states
        .iter()
        .map(|state| {
            if state.name.trim().is_empty() || !names.insert(state.name.clone()) {
                return Err(DescriptorCompileError::InvalidState {
                    node: node_id.0,
                    state: state.name.clone(),
                });
            }
            let index = *node_index_by_id
                .get(&state.pose)
                .ok_or(DescriptorCompileError::UnknownNodeId(state.pose.0))?;
            Ok(State {
                name: state.name.clone(),
                sub_graph_range: index..index + 1,
                tags: state.tags.clone(),
            })
        })
        .collect()
}

fn compile_transitions(
    node_id: AnimationNodeId,
    transitions: &[AnimationTransitionDescriptor],
    states: &[State],
    parameters: &HashMap<AnimationParameterId, ParameterBinding>,
) -> Result<Vec<Transition>, DescriptorCompileError> {
    transitions
        .iter()
        .map(|transition| {
            let target = state_index(states, &transition.target).ok_or_else(|| {
                DescriptorCompileError::InvalidState {
                    node: node_id.0,
                    state: transition.target.clone(),
                }
            })?;
            let source = match &transition.source {
                AnimationTransitionSourceDescriptor::Any => TransitionSource::Any,
                AnimationTransitionSourceDescriptor::State(name) => {
                    TransitionSource::State(state_index(states, name).ok_or_else(|| {
                        DescriptorCompileError::InvalidState {
                            node: node_id.0,
                            state: name.clone(),
                        }
                    })?)
                }
            };
            Ok(Transition {
                source,
                target,
                condition: compile_condition(&transition.condition, parameters)?,
                duration: transition.duration,
                priority: transition.priority,
                interruptible: transition.interruptible,
            })
        })
        .collect()
}

fn state_index(states: &[State], name: &str) -> Option<u16> {
    states
        .iter()
        .position(|state| state.name == name)
        .map(|index| index as u16)
}

fn compile_condition(
    condition: &AnimationConditionDescriptor,
    parameters: &HashMap<AnimationParameterId, ParameterBinding>,
) -> Result<TransitionCondition, DescriptorCompileError> {
    Ok(match condition {
        AnimationConditionDescriptor::Bool {
            parameter,
            expected,
        } => TransitionCondition::BoolParam {
            index: resolve_parameter(parameters, *parameter, ParameterKind::Bool)?,
            expected: *expected,
        },
        AnimationConditionDescriptor::Float {
            parameter,
            op,
            threshold,
        } => TransitionCondition::FloatCompare {
            index: resolve_parameter(parameters, *parameter, ParameterKind::Float)?,
            op: compile_compare_op(*op),
            threshold: *threshold,
        },
        AnimationConditionDescriptor::Int {
            parameter,
            op,
            threshold,
        } => TransitionCondition::IntCompare {
            index: resolve_parameter(parameters, *parameter, ParameterKind::Int)?,
            op: compile_compare_op(*op),
            threshold: *threshold,
        },
        AnimationConditionDescriptor::Trigger { parameter } => TransitionCondition::Trigger {
            index: resolve_parameter(parameters, *parameter, ParameterKind::Trigger)?,
        },
        AnimationConditionDescriptor::ClipEnded => TransitionCondition::ClipEnded,
        AnimationConditionDescriptor::And(children) => TransitionCondition::And(
            children
                .iter()
                .map(|child| compile_condition(child, parameters))
                .collect::<Result<_, _>>()?,
        ),
        AnimationConditionDescriptor::Or(children) => TransitionCondition::Or(
            children
                .iter()
                .map(|child| compile_condition(child, parameters))
                .collect::<Result<_, _>>()?,
        ),
        AnimationConditionDescriptor::Not(child) => {
            TransitionCondition::Not(Box::new(compile_condition(child, parameters)?))
        }
    })
}

fn compile_compare_op(op: AnimationCompareOp) -> CompareOp {
    match op {
        AnimationCompareOp::Greater => CompareOp::Greater,
        AnimationCompareOp::Less => CompareOp::Less,
        AnimationCompareOp::GreaterOrEqual => CompareOp::GreaterEqual,
        AnimationCompareOp::LessOrEqual => CompareOp::LessEqual,
        AnimationCompareOp::Equal => CompareOp::Equal,
        AnimationCompareOp::NotEqual => CompareOp::NotEqual,
    }
}

fn resolve_parameter(
    parameters: &HashMap<AnimationParameterId, ParameterBinding>,
    id: AnimationParameterId,
    expected: ParameterKind,
) -> Result<u16, DescriptorCompileError> {
    let binding = parameters
        .get(&id)
        .ok_or(DescriptorCompileError::UnknownParameterId(id.0))?;
    if binding.kind != expected {
        return Err(DescriptorCompileError::ParameterKindMismatch {
            id: id.0,
            expected,
            actual: binding.kind,
        });
    }
    Ok(binding.index)
}

fn node_slot(
    slots: &HashMap<AnimationNodeId, u8>,
    id: AnimationNodeId,
) -> Result<u8, DescriptorCompileError> {
    slots
        .get(&id)
        .copied()
        .ok_or(DescriptorCompileError::UnknownNodeId(id.0))
}

fn alloc_state(state_offset: &mut u32, size: u32) -> u32 {
    let offset = *state_offset;
    *state_offset += size;
    offset
}

fn push_unique_asset(assets: &mut Vec<AssetId>, asset: AssetId) {
    if !assets.contains(&asset) {
        assets.push(asset);
    }
}

const ANIMATION_GRAPH_MAGIC: &[u8; 4] = b"ACAG";
const ANIMATION_GRAPH_BINARY_VERSION: u16 = 1;

/// Encode the minimal runtime graph that plays a single clip for a skeleton.
///
/// FBX and other model importers use this as the automatic graph for imported
/// animated meshes. Author-authored graphs still use the full descriptor path.
pub fn encode_clip_graph_descriptor(skeleton_id: AssetId, clip_id: AssetId) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(54);
    bytes.extend_from_slice(ANIMATION_GRAPH_MAGIC);
    write_u16(&mut bytes, ANIMATION_GRAPH_BINARY_VERSION);
    write_u16(&mut bytes, 0);
    write_asset_id(&mut bytes, skeleton_id);

    write_u32(&mut bytes, 0);
    write_u32(&mut bytes, 0);

    write_u32(&mut bytes, 1);
    bytes.push(0);
    write_u32(&mut bytes, 1);
    write_asset_id(&mut bytes, clip_id);
    bytes.push(0);

    write_u32(&mut bytes, 1);
    bytes
}

fn write_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_asset_id(bytes: &mut Vec<u8>, asset: AssetId) {
    bytes.extend_from_slice(asset.uuid().as_bytes());
}

pub struct AnimationGraphLoader;

impl AssetLoader for AnimationGraphLoader {
    type Asset = CompiledAnimationGraph;

    fn load(
        &self,
        bytes: &[u8],
        ctx: &mut LoadContext,
    ) -> Result<CompiledAnimationGraph, AssetError> {
        let descriptor = decode_animation_graph_descriptor(bytes)
            .map_err(|err| AssetError::Deserialize(err.to_string()))?;
        for dependency in referenced_assets(&descriptor) {
            ctx.add_dependency(dependency);
        }
        compile_descriptor(&descriptor).map_err(|err| AssetError::Deserialize(err.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acag", "acanimgraph"]
    }
}

#[derive(Debug, Error)]
enum AnimationGraphDecodeError {
    #[error("animation graph binary is truncated")]
    UnexpectedEof,
    #[error("animation graph binary has invalid magic")]
    InvalidMagic,
    #[error("unsupported animation graph binary version {0}")]
    UnsupportedVersion(u16),
    #[error("animation graph binary has trailing bytes")]
    TrailingBytes,
    #[error("animation graph string is not valid UTF-8")]
    InvalidUtf8,
    #[error("invalid animation graph bool byte {0}")]
    InvalidBool(u8),
    #[error("unknown animation parameter kind {0}")]
    UnknownParameterKind(u8),
    #[error("unknown animation node kind {0}")]
    UnknownNodeKind(u8),
    #[error("unknown animation condition kind {0}")]
    UnknownConditionKind(u8),
    #[error("unknown animation compare op {0}")]
    UnknownCompareOp(u8),
    #[error("unknown animation transition source kind {0}")]
    UnknownTransitionSource(u8),
    #[error("unknown chain IK solver {0}")]
    UnknownChainSolver(u8),
    #[error("unknown full-body IK root behavior {0}")]
    UnknownRootBehavior(u8),
}

struct GraphReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> GraphReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn read_exact<const N: usize>(&mut self) -> Result<[u8; N], AnimationGraphDecodeError> {
        let end = self
            .offset
            .checked_add(N)
            .ok_or(AnimationGraphDecodeError::UnexpectedEof)?;
        if end > self.bytes.len() {
            return Err(AnimationGraphDecodeError::UnexpectedEof);
        }
        let mut out = [0u8; N];
        out.copy_from_slice(&self.bytes[self.offset..end]);
        self.offset = end;
        Ok(out)
    }

    fn read_u8(&mut self) -> Result<u8, AnimationGraphDecodeError> {
        Ok(self.read_exact::<1>()?[0])
    }

    fn read_bool(&mut self) -> Result<bool, AnimationGraphDecodeError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            value => Err(AnimationGraphDecodeError::InvalidBool(value)),
        }
    }

    fn read_u16(&mut self) -> Result<u16, AnimationGraphDecodeError> {
        Ok(u16::from_le_bytes(self.read_exact::<2>()?))
    }

    fn read_i16(&mut self) -> Result<i16, AnimationGraphDecodeError> {
        Ok(i16::from_le_bytes(self.read_exact::<2>()?))
    }

    fn read_u32(&mut self) -> Result<u32, AnimationGraphDecodeError> {
        Ok(u32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn read_i32(&mut self) -> Result<i32, AnimationGraphDecodeError> {
        Ok(i32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn read_f32(&mut self) -> Result<f32, AnimationGraphDecodeError> {
        Ok(f32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn read_string(&mut self) -> Result<String, AnimationGraphDecodeError> {
        let len = self.read_u32()? as usize;
        let end = self
            .offset
            .checked_add(len)
            .ok_or(AnimationGraphDecodeError::UnexpectedEof)?;
        if end > self.bytes.len() {
            return Err(AnimationGraphDecodeError::UnexpectedEof);
        }
        let text = std::str::from_utf8(&self.bytes[self.offset..end])
            .map_err(|_| AnimationGraphDecodeError::InvalidUtf8)?
            .to_string();
        self.offset = end;
        Ok(text)
    }

    fn read_asset_id(&mut self) -> Result<AssetId, AnimationGraphDecodeError> {
        Ok(AssetId::from_uuid(Uuid::from_bytes(
            self.read_exact::<16>()?,
        )))
    }

    fn finish(&self) -> Result<(), AnimationGraphDecodeError> {
        if self.offset == self.bytes.len() {
            Ok(())
        } else {
            Err(AnimationGraphDecodeError::TrailingBytes)
        }
    }
}

fn decode_animation_graph_descriptor(
    bytes: &[u8],
) -> Result<AnimationGraphDescriptor, AnimationGraphDecodeError> {
    let mut reader = GraphReader::new(bytes);
    if &reader.read_exact::<4>()? != ANIMATION_GRAPH_MAGIC {
        return Err(AnimationGraphDecodeError::InvalidMagic);
    }
    let version = reader.read_u16()?;
    if version != ANIMATION_GRAPH_BINARY_VERSION {
        return Err(AnimationGraphDecodeError::UnsupportedVersion(version));
    }
    let _flags = reader.read_u16()?;
    let skeleton_id = reader.read_asset_id()?;

    let parameter_count = reader.read_u32()?;
    let mut parameters = Vec::with_capacity(parameter_count as usize);
    for _ in 0..parameter_count {
        parameters.push(read_parameter_descriptor(&mut reader)?);
    }

    let slot_count = reader.read_u32()?;
    let mut slots = Vec::with_capacity(slot_count as usize);
    for _ in 0..slot_count {
        slots.push(AnimationSlotDescriptor {
            id: AnimationSlotId(reader.read_u32()?),
            name: reader.read_string()?,
        });
    }

    let node_count = reader.read_u32()?;
    let mut nodes = Vec::with_capacity(node_count as usize);
    for _ in 0..node_count {
        nodes.push(read_node_descriptor(&mut reader)?);
    }

    let output = AnimationNodeId(reader.read_u32()?);
    reader.finish()?;
    Ok(AnimationGraphDescriptor {
        skeleton_id,
        parameters,
        slots,
        nodes,
        output,
    })
}

fn read_parameter_descriptor(
    reader: &mut GraphReader<'_>,
) -> Result<AnimationParameterDescriptor, AnimationGraphDecodeError> {
    let id = AnimationParameterId(reader.read_u32()?);
    let name = reader.read_string()?;
    let kind = reader.read_u8()?;
    let default_value = match kind {
        0 => AnimationParameterDefault::Float(reader.read_f32()?),
        1 => AnimationParameterDefault::Bool(reader.read_bool()?),
        2 => AnimationParameterDefault::Int(reader.read_i32()?),
        3 => AnimationParameterDefault::Trigger,
        4 => AnimationParameterDefault::Vec3(read_vec3(reader)?),
        value => return Err(AnimationGraphDecodeError::UnknownParameterKind(value)),
    };
    Ok(AnimationParameterDescriptor {
        id,
        name,
        default_value,
    })
}

fn read_node_descriptor(
    reader: &mut GraphReader<'_>,
) -> Result<AnimationNodeDescriptor, AnimationGraphDecodeError> {
    let kind = reader.read_u8()?;
    let id = AnimationNodeId(reader.read_u32()?);
    Ok(match kind {
        0 => AnimationNodeDescriptor::Clip {
            id,
            clip_id: reader.read_asset_id()?,
            speed_parameter: read_optional_parameter(reader)?,
        },
        1 => AnimationNodeDescriptor::Blend {
            id,
            a: read_node_id(reader)?,
            b: read_node_id(reader)?,
            alpha_parameter: read_parameter_id(reader)?,
        },
        2 => {
            let parameter = read_parameter_id(reader)?;
            let entry_count = reader.read_u32()?;
            let mut entries = Vec::with_capacity(entry_count as usize);
            for _ in 0..entry_count {
                entries.push(AnimationBlendSpace1DEntry {
                    position: reader.read_f32()?,
                    clip_id: reader.read_asset_id()?,
                });
            }
            AnimationNodeDescriptor::BlendSpace1D {
                id,
                parameter,
                entries,
            }
        }
        3 => {
            let x_parameter = read_parameter_id(reader)?;
            let y_parameter = read_parameter_id(reader)?;
            let entry_count = reader.read_u32()?;
            let mut entries = Vec::with_capacity(entry_count as usize);
            for _ in 0..entry_count {
                entries.push(AnimationBlendSpace2DEntry {
                    position: [reader.read_f32()?, reader.read_f32()?],
                    clip_id: reader.read_asset_id()?,
                });
            }
            AnimationNodeDescriptor::BlendSpace2D {
                id,
                x_parameter,
                y_parameter,
                entries,
            }
        }
        4 => AnimationNodeDescriptor::AdditiveBlend {
            id,
            base: read_node_id(reader)?,
            additive: read_node_id(reader)?,
            alpha_parameter: read_parameter_id(reader)?,
        },
        5 => AnimationNodeDescriptor::LayerBlend {
            id,
            base: read_node_id(reader)?,
            overlay: read_node_id(reader)?,
            alpha_parameter: read_parameter_id(reader)?,
            mask: read_bone_mask(reader)?,
        },
        6 => {
            let state_count = reader.read_u32()?;
            let mut states = Vec::with_capacity(state_count as usize);
            for _ in 0..state_count {
                let name = reader.read_string()?;
                let pose = read_node_id(reader)?;
                let tag_count = reader.read_u32()?;
                let mut tags = Vec::with_capacity(tag_count as usize);
                for _ in 0..tag_count {
                    tags.push(reader.read_string()?);
                }
                states.push(AnimationStateDescriptor { name, pose, tags });
            }

            let transition_count = reader.read_u32()?;
            let mut transitions = Vec::with_capacity(transition_count as usize);
            for _ in 0..transition_count {
                transitions.push(read_transition_descriptor(reader)?);
            }

            AnimationNodeDescriptor::StateMachine {
                id,
                states,
                transitions,
            }
        }
        7 => {
            let condition_parameter = read_parameter_id(reader)?;
            let branch_count = reader.read_u32()?;
            let mut branches = Vec::with_capacity(branch_count as usize);
            for _ in 0..branch_count {
                branches.push(read_node_id(reader)?);
            }
            AnimationNodeDescriptor::Select {
                id,
                condition_parameter,
                branches,
            }
        }
        8 => AnimationNodeDescriptor::Mirror {
            id,
            input: read_node_id(reader)?,
            mirror_map_id: reader.read_asset_id()?,
        },
        9 => AnimationNodeDescriptor::Inertialize {
            id,
            input: read_node_id(reader)?,
            duration: reader.read_f32()?,
        },
        10 => AnimationNodeDescriptor::IKTwoBone {
            id,
            input: read_node_id(reader)?,
            config: AnimationTwoBoneIKDescriptor {
                root_bone: reader.read_u16()?,
                mid_bone: reader.read_u16()?,
                tip_bone: reader.read_u16()?,
                target_parameter: read_parameter_id(reader)?,
                pole_parameter: read_parameter_id(reader)?,
                weight_parameter: read_parameter_id(reader)?,
            },
        },
        11 => {
            let input = read_node_id(reader)?;
            let chain_count = reader.read_u32()?;
            let mut bone_chain = Vec::with_capacity(chain_count as usize);
            for _ in 0..chain_count {
                bone_chain.push(reader.read_u16()?);
            }
            let target_parameter = read_parameter_id(reader)?;
            let weight_parameter = read_parameter_id(reader)?;
            let solver = read_chain_solver(reader.read_u8()?)?;
            let max_iterations = reader.read_u8()?;
            let convergence_threshold = reader.read_f32()?;
            AnimationNodeDescriptor::IKChain {
                id,
                input,
                config: AnimationChainIKDescriptor {
                    bone_chain,
                    target_parameter,
                    pole_parameter: None,
                    weight_parameter,
                    max_iterations,
                    convergence_threshold,
                    solver,
                },
            }
        }
        12 => {
            let input = read_node_id(reader)?;
            let chain_count = reader.read_u32()?;
            let mut bone_chain = Vec::with_capacity(chain_count as usize);
            for _ in 0..chain_count {
                bone_chain.push(reader.read_u16()?);
            }
            let weight_count = reader.read_u32()?;
            let mut chain_weights = Vec::with_capacity(weight_count as usize);
            for _ in 0..weight_count {
                chain_weights.push(reader.read_f32()?);
            }
            AnimationNodeDescriptor::LookAt {
                id,
                input,
                config: AnimationLookAtDescriptor {
                    bone_chain,
                    chain_weights,
                    target_parameter: read_parameter_id(reader)?,
                    clamp_horizontal: reader.read_f32()?,
                    clamp_vertical: reader.read_f32()?,
                    speed: reader.read_f32()?,
                },
            }
        }
        13 => AnimationNodeDescriptor::FootPlacement {
            id,
            input: read_node_id(reader)?,
            config: FootPlacementConfig {
                left_foot_bone: reader.read_u16()?,
                right_foot_bone: reader.read_u16()?,
                left_ik_chain: read_fixed_bone_chain(reader)?,
                right_ik_chain: read_fixed_bone_chain(reader)?,
                hip_bone: reader.read_u16()?,
                raycast_height: reader.read_f32()?,
                raycast_distance: reader.read_f32()?,
                foot_offset: reader.read_f32()?,
                hip_adjustment_speed: reader.read_f32()?,
                max_correction: reader.read_f32()?,
            },
        },
        14 => {
            let input = read_node_id(reader)?;
            let effector_count = reader.read_u32()?;
            let mut effectors = Vec::with_capacity(effector_count as usize);
            for _ in 0..effector_count {
                effectors.push(AnimationFBIKEffectorDescriptor {
                    bone_index: reader.read_u16()?,
                    target_position_parameter: read_parameter_id(reader)?,
                    target_rotation_parameter: read_parameter_id(reader)?,
                    position_alpha: reader.read_f32()?,
                    rotation_alpha: reader.read_f32()?,
                    strength: reader.read_f32()?,
                    chain_depth: reader.read_u16()?,
                });
            }

            let setting_count = reader.read_u32()?;
            let mut bone_settings = Vec::with_capacity(setting_count as usize);
            for _ in 0..setting_count {
                bone_settings.push(FBIKBoneSetting {
                    bone_index: reader.read_u16()?,
                    rotation_stiffness: reader.read_f32()?,
                    position_stiffness: reader.read_f32()?,
                    preferred_angles: read_vec3(reader)?,
                    use_preferred_angles: reader.read_bool()?,
                    x_limit: AxisLimit::Free,
                    y_limit: AxisLimit::Free,
                    z_limit: AxisLimit::Free,
                });
            }

            AnimationNodeDescriptor::FullBodyIK {
                id,
                input,
                effectors,
                bone_settings,
                solver: FBIKSolverSettings {
                    iterations: reader.read_u8()?,
                    mass_multiplier: reader.read_f32()?,
                    allow_stretch: reader.read_bool()?,
                    max_angle: reader.read_f32()?,
                    over_relaxation: reader.read_f32()?,
                    root_behavior: read_root_behavior(reader.read_u8()?)?,
                },
            }
        }
        15 => AnimationNodeDescriptor::MotionMatch {
            id,
            database_id: reader.read_asset_id()?,
            config: MotionMatchConfig {
                pose_weight: reader.read_f32()?,
                trajectory_weight: reader.read_f32()?,
                query_rate: reader.read_u8()?,
                inertialize_duration: reader.read_f32()?,
                change_threshold: reader.read_f32()?,
                async_queries: false,
            },
        },
        16 => AnimationNodeDescriptor::MontageSlot {
            id,
            slot: AnimationSlotId(reader.read_u32()?),
            source: read_node_id(reader)?,
            mask: read_bone_mask(reader)?,
        },
        value => return Err(AnimationGraphDecodeError::UnknownNodeKind(value)),
    })
}

fn read_transition_descriptor(
    reader: &mut GraphReader<'_>,
) -> Result<AnimationTransitionDescriptor, AnimationGraphDecodeError> {
    let source = match reader.read_u8()? {
        0 => AnimationTransitionSourceDescriptor::State(reader.read_string()?),
        1 => AnimationTransitionSourceDescriptor::Any,
        value => return Err(AnimationGraphDecodeError::UnknownTransitionSource(value)),
    };
    Ok(AnimationTransitionDescriptor {
        source,
        target: reader.read_string()?,
        condition: read_condition_descriptor(reader)?,
        duration: reader.read_f32()?,
        priority: reader.read_i16()?,
        interruptible: reader.read_bool()?,
    })
}

fn read_condition_descriptor(
    reader: &mut GraphReader<'_>,
) -> Result<AnimationConditionDescriptor, AnimationGraphDecodeError> {
    Ok(match reader.read_u8()? {
        0 => AnimationConditionDescriptor::Bool {
            parameter: read_parameter_id(reader)?,
            expected: reader.read_bool()?,
        },
        1 => AnimationConditionDescriptor::Float {
            parameter: read_parameter_id(reader)?,
            op: read_compare_op(reader.read_u8()?)?,
            threshold: reader.read_f32()?,
        },
        2 => AnimationConditionDescriptor::Int {
            parameter: read_parameter_id(reader)?,
            op: read_compare_op(reader.read_u8()?)?,
            threshold: reader.read_i32()?,
        },
        3 => AnimationConditionDescriptor::Trigger {
            parameter: read_parameter_id(reader)?,
        },
        4 => AnimationConditionDescriptor::ClipEnded,
        5 => {
            let count = reader.read_u32()?;
            let mut children = Vec::with_capacity(count as usize);
            for _ in 0..count {
                children.push(read_condition_descriptor(reader)?);
            }
            AnimationConditionDescriptor::And(children)
        }
        6 => {
            let count = reader.read_u32()?;
            let mut children = Vec::with_capacity(count as usize);
            for _ in 0..count {
                children.push(read_condition_descriptor(reader)?);
            }
            AnimationConditionDescriptor::Or(children)
        }
        7 => AnimationConditionDescriptor::Not(Box::new(read_condition_descriptor(reader)?)),
        value => return Err(AnimationGraphDecodeError::UnknownConditionKind(value)),
    })
}

fn read_node_id(
    reader: &mut GraphReader<'_>,
) -> Result<AnimationNodeId, AnimationGraphDecodeError> {
    Ok(AnimationNodeId(reader.read_u32()?))
}

fn read_parameter_id(
    reader: &mut GraphReader<'_>,
) -> Result<AnimationParameterId, AnimationGraphDecodeError> {
    Ok(AnimationParameterId(reader.read_u32()?))
}

fn read_optional_parameter(
    reader: &mut GraphReader<'_>,
) -> Result<Option<AnimationParameterId>, AnimationGraphDecodeError> {
    if reader.read_bool()? {
        Ok(Some(read_parameter_id(reader)?))
    } else {
        Ok(None)
    }
}

fn read_bone_mask(
    reader: &mut GraphReader<'_>,
) -> Result<Option<BoneMask>, AnimationGraphDecodeError> {
    if !reader.read_bool()? {
        return Ok(None);
    }
    let count = reader.read_u32()?;
    let mut weights = Vec::with_capacity(count as usize);
    for _ in 0..count {
        weights.push(reader.read_f32()?);
    }
    Ok(Some(BoneMask { weights }))
}

fn read_vec3(reader: &mut GraphReader<'_>) -> Result<Vec3, AnimationGraphDecodeError> {
    Ok(Vec3::new(
        reader.read_f32()?,
        reader.read_f32()?,
        reader.read_f32()?,
    ))
}

fn read_fixed_bone_chain(
    reader: &mut GraphReader<'_>,
) -> Result<[u16; 3], AnimationGraphDecodeError> {
    Ok([reader.read_u16()?, reader.read_u16()?, reader.read_u16()?])
}

fn read_compare_op(value: u8) -> Result<AnimationCompareOp, AnimationGraphDecodeError> {
    match value {
        0 => Ok(AnimationCompareOp::Greater),
        1 => Ok(AnimationCompareOp::Less),
        2 => Ok(AnimationCompareOp::GreaterOrEqual),
        3 => Ok(AnimationCompareOp::LessOrEqual),
        4 => Ok(AnimationCompareOp::Equal),
        5 => Ok(AnimationCompareOp::NotEqual),
        value => Err(AnimationGraphDecodeError::UnknownCompareOp(value)),
    }
}

fn read_chain_solver(value: u8) -> Result<ChainIKSolver, AnimationGraphDecodeError> {
    match value {
        0 => Ok(ChainIKSolver::CCD),
        1 => Ok(ChainIKSolver::FABRIK),
        value => Err(AnimationGraphDecodeError::UnknownChainSolver(value)),
    }
}

fn read_root_behavior(value: u8) -> Result<FBIKRootBehavior, AnimationGraphDecodeError> {
    match value {
        0 => Ok(FBIKRootBehavior::PrePull),
        1 => Ok(FBIKRootBehavior::Pinned),
        2 => Ok(FBIKRootBehavior::Free),
        value => Err(AnimationGraphDecodeError::UnknownRootBehavior(value)),
    }
}

fn referenced_assets(descriptor: &AnimationGraphDescriptor) -> Vec<AssetId> {
    let mut assets = Vec::new();
    push_dependency(&mut assets, descriptor.skeleton_id);
    for node in &descriptor.nodes {
        match node {
            AnimationNodeDescriptor::Clip { clip_id, .. } => {
                push_dependency(&mut assets, *clip_id);
            }
            AnimationNodeDescriptor::BlendSpace1D { entries, .. } => {
                for entry in entries {
                    push_dependency(&mut assets, entry.clip_id);
                }
            }
            AnimationNodeDescriptor::BlendSpace2D { entries, .. } => {
                for entry in entries {
                    push_dependency(&mut assets, entry.clip_id);
                }
            }
            AnimationNodeDescriptor::Mirror { mirror_map_id, .. } => {
                push_dependency(&mut assets, *mirror_map_id);
            }
            AnimationNodeDescriptor::MotionMatch { database_id, .. } => {
                push_dependency(&mut assets, *database_id);
            }
            AnimationNodeDescriptor::Blend { .. }
            | AnimationNodeDescriptor::AdditiveBlend { .. }
            | AnimationNodeDescriptor::LayerBlend { .. }
            | AnimationNodeDescriptor::StateMachine { .. }
            | AnimationNodeDescriptor::Select { .. }
            | AnimationNodeDescriptor::Inertialize { .. }
            | AnimationNodeDescriptor::IKTwoBone { .. }
            | AnimationNodeDescriptor::IKChain { .. }
            | AnimationNodeDescriptor::LookAt { .. }
            | AnimationNodeDescriptor::FootPlacement { .. }
            | AnimationNodeDescriptor::FullBodyIK { .. }
            | AnimationNodeDescriptor::MontageSlot { .. } => {}
        }
    }
    assets
}

fn push_dependency(assets: &mut Vec<AssetId>, asset: AssetId) {
    if asset != AssetId::NIL && !assets.contains(&asset) {
        assets.push(asset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(_name: &str) -> AssetId {
        AssetId::new()
    }

    fn write_u8(bytes: &mut Vec<u8>, value: u8) {
        bytes.push(value);
    }

    fn write_u16(bytes: &mut Vec<u8>, value: u16) {
        bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut Vec<u8>, value: u32) {
        bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn write_f32(bytes: &mut Vec<u8>, value: f32) {
        bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn write_string(bytes: &mut Vec<u8>, value: &str) {
        write_u32(bytes, value.len() as u32);
        bytes.extend_from_slice(value.as_bytes());
    }

    fn write_asset(bytes: &mut Vec<u8>, asset: AssetId) {
        bytes.extend_from_slice(asset.uuid().as_bytes());
    }

    #[test]
    fn animation_graph_loader_decodes_runtime_binary_shape() {
        let graph_id = AssetId::new();
        let clip_id = AssetId::new();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(ANIMATION_GRAPH_MAGIC);
        write_u16(&mut bytes, ANIMATION_GRAPH_BINARY_VERSION);
        write_u16(&mut bytes, 0);
        write_asset(&mut bytes, AssetId::NIL);

        write_u32(&mut bytes, 1);
        write_u32(&mut bytes, 1);
        write_string(&mut bytes, "speed");
        write_u8(&mut bytes, 0);
        write_f32(&mut bytes, 1.0);

        write_u32(&mut bytes, 1);
        write_u32(&mut bytes, 1);
        write_string(&mut bytes, "UpperBody");

        write_u32(&mut bytes, 2);
        write_u8(&mut bytes, 0);
        write_u32(&mut bytes, 1);
        write_asset(&mut bytes, clip_id);
        write_u8(&mut bytes, 1);
        write_u32(&mut bytes, 1);

        write_u8(&mut bytes, 16);
        write_u32(&mut bytes, 2);
        write_u32(&mut bytes, 1);
        write_u32(&mut bytes, 1);
        write_u8(&mut bytes, 1);
        write_u32(&mut bytes, 1);
        write_f32(&mut bytes, 1.0);

        write_u32(&mut bytes, 2);

        let loader = AnimationGraphLoader;
        let mut ctx = LoadContext::new(graph_id);
        let compiled = loader.load(&bytes, &mut ctx).expect("load graph");

        assert_eq!(compiled.parameter_layout.float_index("speed"), Some(0));
        assert_eq!(compiled.clip_references, vec![clip_id]);
        assert_eq!(ctx.dependencies, vec![clip_id]);
        assert!(matches!(
            compiled.nodes.last(),
            Some(GraphNode::Output { .. })
        ));
        assert!(compiled.nodes.iter().any(|node| {
            matches!(
                node,
                GraphNode::MontageSlot {
                    slot_name,
                    mask: Some(_),
                    ..
                } if slot_name == "UpperBody"
            )
        }));
    }

    #[test]
    fn encode_clip_graph_descriptor_loads_single_clip_graph() {
        let graph_id = AssetId::new();
        let skeleton_id = AssetId::new();
        let clip_id = AssetId::new();
        let bytes = encode_clip_graph_descriptor(skeleton_id, clip_id);

        let loader = AnimationGraphLoader;
        let mut ctx = LoadContext::new(graph_id);
        let compiled = loader.load(&bytes, &mut ctx).expect("load graph");

        assert_eq!(compiled.clip_references, vec![clip_id]);
        assert_eq!(ctx.dependencies, vec![skeleton_id, clip_id]);
    }

    #[test]
    fn compile_descriptor_builds_typed_graph() {
        let speed = AnimationParameterId(1);
        let grounded = AnimationParameterId(2);
        let jump = AnimationParameterId(3);
        let idle = AnimationNodeId(1);
        let walk = AnimationNodeId(2);
        let blend = AnimationNodeId(3);
        let air = AnimationNodeId(4);
        let state_machine = AnimationNodeId(5);

        let descriptor = AnimationGraphDescriptor {
            skeleton_id: asset("skeleton:hero"),
            parameters: vec![
                AnimationParameterDescriptor {
                    id: speed,
                    name: "speed".to_string(),
                    default_value: AnimationParameterDefault::Float(0.0),
                },
                AnimationParameterDescriptor {
                    id: grounded,
                    name: "grounded".to_string(),
                    default_value: AnimationParameterDefault::Bool(true),
                },
                AnimationParameterDescriptor {
                    id: jump,
                    name: "jump".to_string(),
                    default_value: AnimationParameterDefault::Trigger,
                },
            ],
            slots: Vec::new(),
            nodes: vec![
                AnimationNodeDescriptor::Clip {
                    id: idle,
                    clip_id: asset("clip:idle"),
                    speed_parameter: None,
                },
                AnimationNodeDescriptor::Clip {
                    id: walk,
                    clip_id: asset("clip:walk"),
                    speed_parameter: Some(speed),
                },
                AnimationNodeDescriptor::Blend {
                    id: blend,
                    a: idle,
                    b: walk,
                    alpha_parameter: speed,
                },
                AnimationNodeDescriptor::Clip {
                    id: air,
                    clip_id: asset("clip:air"),
                    speed_parameter: None,
                },
                AnimationNodeDescriptor::StateMachine {
                    id: state_machine,
                    states: vec![
                        AnimationStateDescriptor {
                            name: "Grounded".to_string(),
                            pose: blend,
                            tags: vec!["Locomotion".to_string()],
                        },
                        AnimationStateDescriptor {
                            name: "Air".to_string(),
                            pose: air,
                            tags: Vec::new(),
                        },
                    ],
                    transitions: vec![
                        AnimationTransitionDescriptor {
                            source: AnimationTransitionSourceDescriptor::State(
                                "Grounded".to_string(),
                            ),
                            target: "Air".to_string(),
                            condition: AnimationConditionDescriptor::Trigger { parameter: jump },
                            duration: 0.1,
                            priority: 0,
                            interruptible: true,
                        },
                        AnimationTransitionDescriptor {
                            source: AnimationTransitionSourceDescriptor::State("Air".to_string()),
                            target: "Grounded".to_string(),
                            condition: AnimationConditionDescriptor::Bool {
                                parameter: grounded,
                                expected: true,
                            },
                            duration: 0.2,
                            priority: 0,
                            interruptible: true,
                        },
                    ],
                },
            ],
            output: state_machine,
        };

        let compiled = compile_descriptor(&descriptor).expect("compile descriptor");

        assert_eq!(compiled.parameter_layout.float_index("speed"), Some(0));
        assert_eq!(compiled.parameter_layout.bool_index("grounded"), Some(0));
        assert_eq!(compiled.parameter_layout.trigger_index("jump"), Some(0));
        assert_eq!(compiled.max_concurrent_poses, 5);
        assert_eq!(compiled.clip_references.len(), 3);
        assert!(matches!(
            compiled.nodes.last(),
            Some(GraphNode::Output { .. })
        ));
        let state_node = compiled
            .nodes
            .iter()
            .find_map(|node| match node {
                GraphNode::StateMachine {
                    states,
                    transitions,
                    ..
                } => Some((states, transitions)),
                _ => None,
            })
            .expect("state machine node");
        assert_eq!(state_node.0[0].sub_graph_range, 2..3);
        assert_eq!(state_node.1.len(), 2);
    }

    #[test]
    fn compile_descriptor_rejects_parameter_kind_mismatch() {
        let speed = AnimationParameterId(1);
        let a = AnimationNodeId(1);
        let b = AnimationNodeId(2);
        let blend = AnimationNodeId(3);
        let descriptor = AnimationGraphDescriptor {
            skeleton_id: AssetId::NIL,
            parameters: vec![AnimationParameterDescriptor {
                id: speed,
                name: "speed".to_string(),
                default_value: AnimationParameterDefault::Bool(false),
            }],
            slots: Vec::new(),
            nodes: vec![
                AnimationNodeDescriptor::Clip {
                    id: a,
                    clip_id: asset("clip:a"),
                    speed_parameter: None,
                },
                AnimationNodeDescriptor::Clip {
                    id: b,
                    clip_id: asset("clip:b"),
                    speed_parameter: None,
                },
                AnimationNodeDescriptor::Blend {
                    id: blend,
                    a,
                    b,
                    alpha_parameter: speed,
                },
            ],
            output: blend,
        };

        assert!(matches!(
            compile_descriptor(&descriptor),
            Err(DescriptorCompileError::ParameterKindMismatch { .. })
        ));
    }
}
