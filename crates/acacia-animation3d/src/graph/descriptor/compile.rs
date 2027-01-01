use acacia_animation_core::engine::{
    parameter_layout_bool_defaults_mut, parameter_layout_bool_names_mut, parameter_layout_float_defaults_mut,
    parameter_layout_float_names_mut, parameter_layout_int_defaults_mut, parameter_layout_int_names_mut,
    parameter_layout_trigger_names_mut, parameter_layout_vec3_defaults_mut, parameter_layout_vec3_names_mut,
};
use acacia_core::engine::ToGlam;
use acacia_value::Value;

use super::emit::{EmitNodeContext, emit_node};
use super::*;

mod ownership;

pub fn compile_descriptor(descriptor: &AnimationGraphDescriptor) -> Result<AnimationGraph3D, DescriptorCompileError> {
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
    let layout = ownership::layout(&sorted_ids, &node_by_id, descriptor.output);
    // Each node writes its own pose slot, and slots and their count are `u8`.
    let max_poses = usize::from(u8::MAX);
    if layout.order.len() > max_poses {
        return Err(DescriptorCompileError::TooManyNodes {
            count: layout.order.len(),
            max: max_poses,
        });
    }
    // A channel precedes the nodes its states own, so every slot is known
    // before any node is emitted.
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
    let source_by_node = descriptor
        .source_nodes
        .iter()
        .map(|source| (source.node, source.source))
        .collect::<HashMap<_, _>>();

    for (index, node_id) in layout.order.iter().enumerate() {
        let source = node_by_id[node_id];
        nodes.push(emit_node(
            source,
            index as u8,
            EmitNodeContext {
                slot_by_node: &slot_by_node,
                node_index_by_id: &node_index_by_id,
                state_nodes: &layout.states,
                slots: &slots,
                parameters: &parameter_bindings,
                state_offset: &mut state_offset,
                clip_references: &mut clip_references,
            },
        )?);
        metadata.push(StateDebugInfo {
            node_name: format!("{}_{}", source.kind_name(), source.id().0),
            editor_position: [0.0, 0.0],
            node_type: source.kind_name().to_string(),
            source_node: source_by_node.get(node_id).copied(),
            source_id: source.id().0,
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
        source_node: None,
        source_id: 0,
    });

    Ok(AnimationGraph3D {
        skeleton_id: descriptor.skeleton_id,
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
) -> Result<(ParameterLayout, HashMap<AnimationParameterId, ParameterBinding>), DescriptorCompileError> {
    let mut layout = ParameterLayout::default();
    let mut bindings = HashMap::new();
    let mut names = HashSet::new();

    for parameter in parameters {
        if parameter.id.0 == 0 || bindings.contains_key(&parameter.id) {
            return Err(DescriptorCompileError::DuplicateParameterId(parameter.id.0));
        }
        if parameter.name.trim().is_empty() || !names.insert(parameter.name.clone()) {
            return Err(DescriptorCompileError::DuplicateParameterName(parameter.name.clone()));
        }

        let binding = match (parameter.kind, &parameter.default_value) {
            (AnimationParameterKind::Float, Value::Float(default)) => {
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
                let default = i32::try_from(*default).map_err(|_| DescriptorCompileError::InvalidParameterDefault {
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
            (AnimationParameterKind::Vec3, Value::Vec3(default)) => {
                let index = parameter_layout_vec3_names_mut(&mut layout).len() as u16;
                parameter_layout_vec3_names_mut(&mut layout).insert(parameter.name.clone(), index);
                parameter_layout_vec3_defaults_mut(&mut layout).push(default.to_glam());
                ParameterBinding {
                    kind: AnimationParameterKind::Vec3,
                    index,
                }
            }
            (kind, _) => {
                return Err(DescriptorCompileError::InvalidParameterDefault {
                    id: parameter.id.0,
                    kind,
                });
            }
        };
        bindings.insert(parameter.id, binding);
    }

    Ok((layout, bindings))
}

fn build_slots(slots: &[AnimationSlotDescriptor]) -> Result<HashMap<AnimationSlotId, String>, DescriptorCompileError> {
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
        return Err(DescriptorCompileError::CycleDetected);
    }
    Ok(sorted)
}

fn node_dependencies(node: &AnimationNodeDescriptor) -> Vec<AnimationNodeId> {
    match node {
        AnimationNodeDescriptor::Clip { .. }
        | AnimationNodeDescriptor::RestPose { .. }
        | AnimationNodeDescriptor::MotionMatch { .. } => Vec::new(),
        AnimationNodeDescriptor::Blend { a, b, .. } => vec![*a, *b],
        AnimationNodeDescriptor::BlendSpace1D { .. } | AnimationNodeDescriptor::BlendSpace2D { .. } => Vec::new(),
        AnimationNodeDescriptor::AdditiveBlend { base, additive, .. } => vec![*base, *additive],
        AnimationNodeDescriptor::LayerBlend { base, overlay, .. } => vec![*base, *overlay],
        AnimationNodeDescriptor::PlaybackChannel { states, .. } => states.iter().map(|state| state.pose).collect(),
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
