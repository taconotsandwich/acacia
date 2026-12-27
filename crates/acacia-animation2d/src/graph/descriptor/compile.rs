//! Validation, topological sorting, and compilation from
//! [`AnimationGraph2DDescriptor`] into [`AnimationGraph2D`].

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use acacia_animation_core::engine::{
    parameter_layout_bool_defaults_mut, parameter_layout_bool_names_mut, parameter_layout_float_defaults_mut,
    parameter_layout_float_names_mut, parameter_layout_int_defaults_mut, parameter_layout_int_names_mut,
    parameter_layout_trigger_names_mut,
};
use acacia_animation_core::{
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind,
    AnimationSlotDescriptor, AnimationSlotId, ParameterLayout,
};
use acacia_core::AssetId;
use acacia_value::Value;

use crate::graph::node::{
    AnimationGraph2D, BlendEntry1D2D, BlendEntry2D2D, GraphNode2D, PLAYBACK_CHANNEL_STATE_BYTES_2D, State2D,
    StateDebugInfo2D,
};

use super::ownership;
use super::{AnimationGraph2DDescriptor, AnimationNode2DDescriptor, DescriptorCompileError2D};

const MAX_GRAPH_PARAMETERS_2D: usize = 1_024;
const MAX_GRAPH_SLOTS_2D: usize = 256;
const MAX_BLEND_SPACE_ENTRIES_2D: usize = 256;
const MAX_PLAYBACK_CHANNEL_STATES_2D: usize = 256;
const MAX_STATE_TAGS_2D: usize = 256;

#[derive(Debug, Clone, Copy)]
struct ParameterBinding {
    kind: AnimationParameterKind,
    index: u16,
}

/// Validates and compiles `descriptor` into a flat pose-slot [`AnimationGraph2D`].
pub fn compile_descriptor_2d(
    descriptor: &AnimationGraph2DDescriptor,
) -> Result<AnimationGraph2D, DescriptorCompileError2D> {
    if descriptor.nodes.is_empty() {
        return Err(DescriptorCompileError2D::EmptyGraph);
    }
    let max_poses = usize::from(u8::MAX);
    if descriptor.nodes.len() > max_poses {
        return Err(DescriptorCompileError2D::TooManyNodes {
            count: descriptor.nodes.len(),
            max: max_poses,
        });
    }
    if descriptor.parameters.len() > MAX_GRAPH_PARAMETERS_2D {
        return Err(DescriptorCompileError2D::TooManyParameters {
            count: descriptor.parameters.len(),
            max: MAX_GRAPH_PARAMETERS_2D,
        });
    }
    if descriptor.slots.len() > MAX_GRAPH_SLOTS_2D {
        return Err(DescriptorCompileError2D::TooManySlots {
            count: descriptor.slots.len(),
            max: MAX_GRAPH_SLOTS_2D,
        });
    }
    if descriptor.output.0 == 0 {
        return Err(DescriptorCompileError2D::EmptyOutput);
    }

    let (parameter_layout, parameter_bindings) = build_parameter_layout(&descriptor.parameters)?;
    let slots = build_slots(&descriptor.slots)?;
    let node_by_id = build_node_map(&descriptor.nodes)?;
    if !node_by_id.contains_key(&descriptor.output) {
        return Err(DescriptorCompileError2D::UnknownNodeId(descriptor.output.0));
    }

    let sorted_ids = topological_sort(&descriptor.nodes, &node_by_id)?;
    let layout = ownership::layout(&sorted_ids, &node_by_id, descriptor.output);
    let max_poses = usize::from(u8::MAX);
    if layout.order.len() > max_poses {
        return Err(DescriptorCompileError2D::TooManyNodes {
            count: layout.order.len(),
            max: max_poses,
        });
    }

    let mut slot_by_node = HashMap::new();
    let mut node_index_by_id = HashMap::new();
    for (index, node_id) in layout.order.iter().enumerate() {
        slot_by_node.insert(*node_id, index as u8);
        node_index_by_id.insert(*node_id, index as u16);
    }

    let mut state_offset = 0u32;
    let mut clip_references = Vec::new();
    let mut nodes = Vec::with_capacity(layout.order.len() + 1);
    let mut metadata = Vec::with_capacity(layout.order.len() + 1);
    let source_by_node: HashMap<AnimationNodeId, uuid::Uuid> = descriptor
        .source_nodes
        .iter()
        .map(|src| (src.node, src.source))
        .collect();

    for (index, node_id) in layout.order.iter().enumerate() {
        let source = node_by_id[node_id];
        nodes.push(emit_node(
            source,
            index as u8,
            EmitContext {
                slot_by_node: &slot_by_node,
                node_index_by_id: &node_index_by_id,
                state_nodes: &layout.states,
                slots: &slots,
                parameters: &parameter_bindings,
                state_offset: &mut state_offset,
                clip_references: &mut clip_references,
            },
        )?);
        metadata.push(StateDebugInfo2D {
            node_name: format!("{}_{}", source.kind_name(), source.id().0),
            editor_position: [0.0, 0.0],
            node_type: source.kind_name().to_string(),
            source_node: source_by_node.get(node_id).copied(),
            source_id: source.id().0,
        });
    }

    let output_slot = *slot_by_node
        .get(&descriptor.output)
        .ok_or(DescriptorCompileError2D::UnknownNodeId(descriptor.output.0))?;
    nodes.push(GraphNode2D::Output { input: output_slot });
    metadata.push(StateDebugInfo2D {
        node_name: "Output".to_string(),
        editor_position: [0.0, 0.0],
        node_type: "Output".to_string(),
        source_node: None,
        source_id: 0,
    });

    Ok(AnimationGraph2D {
        skeleton_id: descriptor.skeleton_id,
        nodes,
        parameter_layout,
        clip_references,
        max_concurrent_poses: slot_by_node.len() as u8,
        state_size: state_offset,
        state_metadata: metadata,
    })
}

struct EmitContext<'a> {
    slot_by_node: &'a HashMap<AnimationNodeId, u8>,
    node_index_by_id: &'a HashMap<AnimationNodeId, u16>,
    state_nodes: &'a HashMap<AnimationNodeId, Vec<Range<u16>>>,
    slots: &'a HashMap<AnimationSlotId, String>,
    parameters: &'a HashMap<AnimationParameterId, ParameterBinding>,
    state_offset: &'a mut u32,
    clip_references: &'a mut Vec<AssetId>,
}

fn require_slot(map: &HashMap<AnimationNodeId, u8>, id: AnimationNodeId) -> Result<u8, DescriptorCompileError2D> {
    map.get(&id)
        .copied()
        .ok_or(DescriptorCompileError2D::UnknownNodeId(id.0))
}

fn require_param(
    map: &HashMap<AnimationParameterId, ParameterBinding>,
    id: AnimationParameterId,
    expected: AnimationParameterKind,
) -> Result<u16, DescriptorCompileError2D> {
    let binding = map
        .get(&id)
        .copied()
        .ok_or(DescriptorCompileError2D::UnknownParameterId(id.0))?;
    if binding.kind != expected {
        return Err(DescriptorCompileError2D::ParameterKindMismatch {
            id: id.0,
            expected,
            actual: binding.kind,
        });
    }
    Ok(binding.index)
}

fn push_clip_ref(refs: &mut Vec<AssetId>, clip_id: AssetId) {
    if clip_id != AssetId::NIL && !refs.contains(&clip_id) {
        refs.push(clip_id);
    }
}

fn alloc_state(offset: &mut u32, size: u32) -> Result<u32, DescriptorCompileError2D> {
    let start = *offset;
    *offset = offset
        .checked_add(size)
        .ok_or(DescriptorCompileError2D::StateBudgetExceeded)?;
    Ok(start)
}

fn emit_node(
    source: &AnimationNode2DDescriptor,
    out: u8,
    ctx: EmitContext<'_>,
) -> Result<GraphNode2D, DescriptorCompileError2D> {
    match source {
        AnimationNode2DDescriptor::RestPose { .. } => Ok(GraphNode2D::RestPose { out }),
        AnimationNode2DDescriptor::Clip {
            id,
            clip_id,
            loop_mode,
            speed,
            speed_parameter,
        } => {
            if !speed.is_finite() {
                return Err(DescriptorCompileError2D::InvalidNodeInput {
                    node: id.0,
                    reason: "clip speed must be finite".into(),
                });
            }
            let speed_param = speed_parameter
                .map(|param_id| require_param(ctx.parameters, param_id, AnimationParameterKind::Float))
                .transpose()?;
            push_clip_ref(ctx.clip_references, *clip_id);
            let cursor_offset = alloc_state(ctx.state_offset, 4)?;
            Ok(GraphNode2D::Clip {
                clip_id: *clip_id,
                loop_mode: *loop_mode,
                speed: *speed,
                speed_param,
                cursor_offset,
                out,
            })
        }
        AnimationNode2DDescriptor::Blend2 {
            id,
            a,
            b,
            alpha,
            alpha_parameter,
            mask,
        } => {
            if !alpha.is_finite() {
                return Err(DescriptorCompileError2D::InvalidNodeInput {
                    node: id.0,
                    reason: "blend alpha must be finite".into(),
                });
            }
            let alpha_param = alpha_parameter
                .map(|param_id| require_param(ctx.parameters, param_id, AnimationParameterKind::Float))
                .transpose()?;
            Ok(GraphNode2D::Blend2 {
                a: require_slot(ctx.slot_by_node, *a)?,
                b: require_slot(ctx.slot_by_node, *b)?,
                alpha: alpha.clamp(0.0, 1.0),
                alpha_param,
                mask: mask.clone(),
                out,
            })
        }
        AnimationNode2DDescriptor::Additive {
            id,
            base,
            additive,
            alpha,
            alpha_parameter,
            mask,
        } => {
            if !alpha.is_finite() {
                return Err(DescriptorCompileError2D::InvalidNodeInput {
                    node: id.0,
                    reason: "additive alpha must be finite".into(),
                });
            }
            let alpha_param = alpha_parameter
                .map(|param_id| require_param(ctx.parameters, param_id, AnimationParameterKind::Float))
                .transpose()?;
            Ok(GraphNode2D::Additive {
                base: require_slot(ctx.slot_by_node, *base)?,
                additive: require_slot(ctx.slot_by_node, *additive)?,
                alpha: alpha.clamp(0.0, 1.0),
                alpha_param,
                mask: mask.clone(),
                out,
            })
        }
        AnimationNode2DDescriptor::BlendSpace1D {
            id,
            parameter,
            entries,
            sync,
        } => {
            if entries.len() > MAX_BLEND_SPACE_ENTRIES_2D {
                return Err(DescriptorCompileError2D::InvalidNodeInput {
                    node: id.0,
                    reason: format!(
                        "blend space 1D entry count {} exceeds maximum {MAX_BLEND_SPACE_ENTRIES_2D}",
                        entries.len()
                    ),
                });
            }
            let param = require_param(ctx.parameters, *parameter, AnimationParameterKind::Float)?;
            let mut compiled_entries = Vec::with_capacity(entries.len());
            for entry in entries {
                if !entry.position.is_finite() {
                    return Err(DescriptorCompileError2D::InvalidNodeInput {
                        node: id.0,
                        reason: "blend space 1D entry position must be finite".into(),
                    });
                }
                push_clip_ref(ctx.clip_references, entry.clip_id);
                compiled_entries.push(BlendEntry1D2D {
                    position: entry.position,
                    clip_id: entry.clip_id,
                    loop_mode: entry.loop_mode,
                    cursor_offset: alloc_state(ctx.state_offset, 4)?,
                });
            }
            Ok(GraphNode2D::BlendSpace1D {
                entries: compiled_entries,
                param,
                sync: sync.clone(),
                out,
            })
        }
        AnimationNode2DDescriptor::BlendSpace2D {
            id,
            x_parameter,
            y_parameter,
            entries,
            sync,
        } => {
            if entries.len() > MAX_BLEND_SPACE_ENTRIES_2D {
                return Err(DescriptorCompileError2D::InvalidNodeInput {
                    node: id.0,
                    reason: format!(
                        "blend space 2D entry count {} exceeds maximum {MAX_BLEND_SPACE_ENTRIES_2D}",
                        entries.len()
                    ),
                });
            }
            let param_x = require_param(ctx.parameters, *x_parameter, AnimationParameterKind::Float)?;
            let param_y = require_param(ctx.parameters, *y_parameter, AnimationParameterKind::Float)?;
            let mut compiled_entries = Vec::with_capacity(entries.len());
            for entry in entries {
                if !entry.position[0].is_finite() || !entry.position[1].is_finite() {
                    return Err(DescriptorCompileError2D::InvalidNodeInput {
                        node: id.0,
                        reason: "blend space 2D entry position must be finite".into(),
                    });
                }
                push_clip_ref(ctx.clip_references, entry.clip_id);
                compiled_entries.push(BlendEntry2D2D {
                    position: entry.position,
                    clip_id: entry.clip_id,
                    loop_mode: entry.loop_mode,
                    cursor_offset: alloc_state(ctx.state_offset, 4)?,
                });
            }
            Ok(GraphNode2D::BlendSpace2D {
                entries: compiled_entries,
                param_x,
                param_y,
                sync: sync.clone(),
                out,
            })
        }
        AnimationNode2DDescriptor::PlaybackChannel { id, states } => {
            if states.is_empty() {
                return Err(DescriptorCompileError2D::InvalidNodeInput {
                    node: id.0,
                    reason: "playback channel must declare at least one state".into(),
                });
            }
            if states.len() > MAX_PLAYBACK_CHANNEL_STATES_2D {
                return Err(DescriptorCompileError2D::InvalidNodeInput {
                    node: id.0,
                    reason: format!(
                        "playback channel state count {} exceeds maximum {MAX_PLAYBACK_CHANNEL_STATES_2D}",
                        states.len()
                    ),
                });
            }
            let mut seen_names = HashSet::with_capacity(states.len());
            let owned_ranges = ctx.state_nodes.get(id);
            let mut compiled_states = Vec::with_capacity(states.len());
            for (idx, state) in states.iter().enumerate() {
                if state.name.trim().is_empty()
                    || !seen_names.insert(state.name.as_str())
                    || state.tags.len() > MAX_STATE_TAGS_2D
                {
                    return Err(DescriptorCompileError2D::InvalidState {
                        node: id.0,
                        state: state.name.clone(),
                    });
                }
                let pose = ctx
                    .node_index_by_id
                    .get(&state.pose)
                    .copied()
                    .ok_or(DescriptorCompileError2D::UnknownNodeId(state.pose.0))?;
                let nodes = owned_ranges.and_then(|ranges| ranges.get(idx)).cloned().unwrap_or(0..0);
                compiled_states.push(State2D {
                    name: state.name.clone(),
                    pose: Some(pose),
                    nodes,
                    tags: state.tags.clone(),
                });
            }
            let state_offset = alloc_state(ctx.state_offset, PLAYBACK_CHANNEL_STATE_BYTES_2D)?;
            Ok(GraphNode2D::PlaybackChannel {
                id: id.0,
                states: compiled_states,
                state_offset,
                out,
            })
        }
        AnimationNode2DDescriptor::MontageSlot { slot, source, mask, .. } => {
            let slot_name = ctx
                .slots
                .get(slot)
                .cloned()
                .ok_or(DescriptorCompileError2D::UnknownSlotId(slot.0))?;
            Ok(GraphNode2D::MontageSlot {
                slot_name,
                source: require_slot(ctx.slot_by_node, *source)?,
                mask: mask.clone(),
                out,
            })
        }
    }
}

fn build_parameter_layout(
    parameters: &[AnimationParameterDescriptor],
) -> Result<(ParameterLayout, HashMap<AnimationParameterId, ParameterBinding>), DescriptorCompileError2D> {
    let mut layout = ParameterLayout::default();
    let mut bindings = HashMap::new();
    let mut names = HashSet::new();

    for parameter in parameters {
        if parameter.id.0 == 0 || bindings.contains_key(&parameter.id) {
            return Err(DescriptorCompileError2D::DuplicateParameterId(parameter.id.0));
        }
        if parameter.name.trim().is_empty() || !names.insert(parameter.name.clone()) {
            return Err(DescriptorCompileError2D::DuplicateParameterName(parameter.name.clone()));
        }

        let binding = match (parameter.kind, &parameter.default_value) {
            (AnimationParameterKind::Float, Value::Float(default)) if default.is_finite() => {
                let index = parameter_layout_float_names_mut(&mut layout).len() as u16;
                parameter_layout_float_names_mut(&mut layout).insert(parameter.name.clone(), index);
                parameter_layout_float_defaults_mut(&mut layout).push(*default as f32);
                ParameterBinding {
                    kind: AnimationParameterKind::Float,
                    index,
                }
            }
            (AnimationParameterKind::Bool, Value::Bool(default)) => {
                let index = parameter_layout_bool_names_mut(&mut layout).len() as u16;
                parameter_layout_bool_names_mut(&mut layout).insert(parameter.name.clone(), index);
                parameter_layout_bool_defaults_mut(&mut layout).push(*default);
                ParameterBinding {
                    kind: AnimationParameterKind::Bool,
                    index,
                }
            }
            (AnimationParameterKind::Int, Value::Int(default)) => {
                let default =
                    i32::try_from(*default).map_err(|_| DescriptorCompileError2D::InvalidParameterDefault {
                        id: parameter.id.0,
                        kind: parameter.kind,
                    })?;
                let index = parameter_layout_int_names_mut(&mut layout).len() as u16;
                parameter_layout_int_names_mut(&mut layout).insert(parameter.name.clone(), index);
                parameter_layout_int_defaults_mut(&mut layout).push(default);
                ParameterBinding {
                    kind: AnimationParameterKind::Int,
                    index,
                }
            }
            (AnimationParameterKind::Trigger, Value::Bool(_)) => {
                let index = parameter_layout_trigger_names_mut(&mut layout).len() as u16;
                parameter_layout_trigger_names_mut(&mut layout).insert(parameter.name.clone(), index);
                ParameterBinding {
                    kind: AnimationParameterKind::Trigger,
                    index,
                }
            }
            (kind, _) => {
                return Err(DescriptorCompileError2D::InvalidParameterDefault {
                    id: parameter.id.0,
                    kind,
                });
            }
        };
        bindings.insert(parameter.id, binding);
    }

    Ok((layout, bindings))
}

fn build_slots(
    slots: &[AnimationSlotDescriptor],
) -> Result<HashMap<AnimationSlotId, String>, DescriptorCompileError2D> {
    let mut ids = HashMap::new();
    let mut names = HashSet::new();
    for slot in slots {
        if slot.id.0 == 0 || ids.contains_key(&slot.id) {
            return Err(DescriptorCompileError2D::DuplicateSlotId(slot.id.0));
        }
        if slot.name.trim().is_empty() || !names.insert(slot.name.clone()) {
            return Err(DescriptorCompileError2D::DuplicateSlotName(slot.name.clone()));
        }
        ids.insert(slot.id, slot.name.clone());
    }
    Ok(ids)
}

fn build_node_map(
    nodes: &[AnimationNode2DDescriptor],
) -> Result<HashMap<AnimationNodeId, &AnimationNode2DDescriptor>, DescriptorCompileError2D> {
    let mut map = HashMap::new();
    for node in nodes {
        let id = node.id();
        if id.0 == 0 || map.insert(id, node).is_some() {
            return Err(DescriptorCompileError2D::DuplicateNodeId(id.0));
        }
    }
    Ok(map)
}

fn topological_sort(
    nodes: &[AnimationNode2DDescriptor],
    node_by_id: &HashMap<AnimationNodeId, &AnimationNode2DDescriptor>,
) -> Result<Vec<AnimationNodeId>, DescriptorCompileError2D> {
    let mut dependency_count: HashMap<AnimationNodeId, usize> = HashMap::new();
    let mut dependents: HashMap<AnimationNodeId, Vec<AnimationNodeId>> = HashMap::new();

    for node in nodes {
        let id = node.id();
        let dependencies = node_dependencies(node);
        for dep in &dependencies {
            if !node_by_id.contains_key(dep) {
                return Err(DescriptorCompileError2D::UnknownNodeId(dep.0));
            }
            dependents.entry(*dep).or_default().push(id);
        }
        dependency_count.insert(id, dependencies.len());
    }

    let mut ready: Vec<AnimationNodeId> = dependency_count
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
                let count = dependency_count.get_mut(child).expect("known dependent node");
                *count -= 1;
                if *count == 0 {
                    ready.push(*child);
                    ready.sort_by_key(|id| id.0);
                }
            }
        }
    }

    if sorted.len() != nodes.len() {
        return Err(DescriptorCompileError2D::CycleDetected);
    }
    Ok(sorted)
}

pub(super) fn node_dependencies(node: &AnimationNode2DDescriptor) -> Vec<AnimationNodeId> {
    match node {
        AnimationNode2DDescriptor::RestPose { .. }
        | AnimationNode2DDescriptor::Clip { .. }
        | AnimationNode2DDescriptor::BlendSpace1D { .. }
        | AnimationNode2DDescriptor::BlendSpace2D { .. } => Vec::new(),
        AnimationNode2DDescriptor::Blend2 { a, b, .. } => vec![*a, *b],
        AnimationNode2DDescriptor::Additive { base, additive, .. } => vec![*base, *additive],
        AnimationNode2DDescriptor::PlaybackChannel { states, .. } => states.iter().map(|s| s.pose).collect(),
        AnimationNode2DDescriptor::MontageSlot { source, .. } => vec![*source],
    }
}
