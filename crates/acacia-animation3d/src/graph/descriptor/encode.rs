use acacia_core::AssetId;
use acacia_core::engine::ToGlam;
use acacia_value::Value;
use glam::Vec3;

use crate::graph::node::{AnimationAxisLimit, ChainIKSolver, FullBodyIKRootBehavior};
use acacia_animation_core::BoneMask;

use super::{
    ANIMATION_GRAPH_BINARY_VERSION, ANIMATION_GRAPH_MAGIC, AnimationGraphDescriptor, AnimationNodeDescriptor,
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind,
};

struct GraphWriter {
    bytes: Vec<u8>,
}

impl GraphWriter {
    fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    fn finish(self) -> Vec<u8> {
        self.bytes
    }

    fn write_u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    fn write_bool(&mut self, value: bool) {
        self.write_u8(u8::from(value));
    }

    fn write_u16(&mut self, value: u16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn write_u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn write_i32(&mut self, value: i32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn write_f32(&mut self, value: f32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn write_string(&mut self, value: &str) {
        self.write_u32(value.len() as u32);
        self.bytes.extend_from_slice(value.as_bytes());
    }

    fn write_asset_id(&mut self, asset_id: AssetId) {
        self.bytes.extend_from_slice(asset_id.value().as_bytes());
    }
}

pub fn encode_animation_graph_descriptor(descriptor: &AnimationGraphDescriptor) -> Vec<u8> {
    let mut writer = GraphWriter::new();
    writer.bytes.extend_from_slice(ANIMATION_GRAPH_MAGIC);
    writer.write_u16(ANIMATION_GRAPH_BINARY_VERSION);
    writer.write_u16(0);
    writer.write_asset_id(descriptor.skeleton_id);

    writer.write_u32(descriptor.parameters.len() as u32);
    for parameter in &descriptor.parameters {
        write_parameter_descriptor(&mut writer, parameter);
    }

    writer.write_u32(descriptor.slots.len() as u32);
    for slot in &descriptor.slots {
        writer.write_u32(slot.id.0);
        writer.write_string(&slot.name);
    }

    writer.write_u32(descriptor.nodes.len() as u32);
    for node in &descriptor.nodes {
        write_node_descriptor(&mut writer, node);
    }

    writer.write_u32(descriptor.output.0);

    writer.write_u32(descriptor.source_nodes.len() as u32);
    for source in &descriptor.source_nodes {
        writer.write_u32(source.node.0);
        writer.bytes.extend_from_slice(source.source.as_bytes());
    }
    writer.finish()
}

fn write_parameter_descriptor(writer: &mut GraphWriter, parameter: &AnimationParameterDescriptor) {
    writer.write_u32(parameter.id.0);
    writer.write_string(&parameter.name);
    match (parameter.kind, &parameter.default_value) {
        (AnimationParameterKind::Float, Value::Float(value)) => {
            writer.write_u8(0);
            writer.write_f32(*value as f32);
        }
        (AnimationParameterKind::Bool, Value::Bool(value)) => {
            writer.write_u8(1);
            writer.write_bool(*value);
        }
        (AnimationParameterKind::Int, Value::Int(value)) => {
            writer.write_u8(2);
            writer.write_i32(*value as i32);
        }
        (AnimationParameterKind::Trigger, _) => writer.write_u8(3),
        (AnimationParameterKind::Vec3, Value::Vec3(value)) => {
            writer.write_u8(4);
            write_vec3(writer, value.to_glam());
        }
        (kind, _) => match kind {
            AnimationParameterKind::Float => {
                writer.write_u8(0);
                writer.write_f32(0.0);
            }
            AnimationParameterKind::Bool => {
                writer.write_u8(1);
                writer.write_bool(false);
            }
            AnimationParameterKind::Int => {
                writer.write_u8(2);
                writer.write_i32(0);
            }
            AnimationParameterKind::Trigger => writer.write_u8(3),
            AnimationParameterKind::Vec3 => {
                writer.write_u8(4);
                write_vec3(writer, Vec3::ZERO);
            }
        },
    }
}

fn write_node_descriptor(writer: &mut GraphWriter, node: &AnimationNodeDescriptor) {
    match node {
        AnimationNodeDescriptor::Clip {
            id,
            clip,
            speed_parameter,
        } => {
            write_node_header(writer, 0, *id);
            write_clip_source(writer, *clip);
            write_optional_parameter(writer, *speed_parameter);
        }
        AnimationNodeDescriptor::Blend {
            id,
            a,
            b,
            alpha_parameter,
        } => {
            write_node_header(writer, 1, *id);
            write_node_id(writer, *a);
            write_node_id(writer, *b);
            write_parameter_id(writer, *alpha_parameter);
        }
        AnimationNodeDescriptor::BlendSpace1D { id, parameter, entries } => {
            write_node_header(writer, 2, *id);
            write_parameter_id(writer, *parameter);
            writer.write_u32(entries.len() as u32);
            for entry in entries {
                writer.write_f32(entry.position);
                write_clip_source(writer, entry.clip);
            }
        }
        AnimationNodeDescriptor::BlendSpace2D {
            id,
            x_parameter,
            y_parameter,
            entries,
        } => {
            write_node_header(writer, 3, *id);
            write_parameter_id(writer, *x_parameter);
            write_parameter_id(writer, *y_parameter);
            writer.write_u32(entries.len() as u32);
            for entry in entries {
                writer.write_f32(entry.position[0]);
                writer.write_f32(entry.position[1]);
                write_clip_source(writer, entry.clip);
            }
        }
        AnimationNodeDescriptor::AdditiveBlend {
            id,
            base,
            additive,
            alpha_parameter,
        } => {
            write_node_header(writer, 4, *id);
            write_node_id(writer, *base);
            write_node_id(writer, *additive);
            write_parameter_id(writer, *alpha_parameter);
        }
        AnimationNodeDescriptor::LayerBlend {
            id,
            base,
            overlay,
            mask,
            alpha_parameter,
        } => {
            write_node_header(writer, 5, *id);
            write_node_id(writer, *base);
            write_node_id(writer, *overlay);
            write_parameter_id(writer, *alpha_parameter);
            write_bone_mask(writer, mask.as_ref());
        }
        AnimationNodeDescriptor::PlaybackChannel { id, states } => {
            write_node_header(writer, 6, *id);
            writer.write_u32(states.len() as u32);
            for state in states {
                writer.write_string(&state.name);
                write_node_id(writer, state.pose);
                writer.write_u32(state.tags.len() as u32);
                for tag in &state.tags {
                    writer.write_string(tag);
                }
            }
        }
        AnimationNodeDescriptor::Select {
            id,
            condition_parameter,
            branches,
        } => {
            write_node_header(writer, 7, *id);
            write_parameter_id(writer, *condition_parameter);
            writer.write_u32(branches.len() as u32);
            for branch in branches {
                write_node_id(writer, *branch);
            }
        }
        AnimationNodeDescriptor::Mirror {
            id,
            input,
            mirror_map_id,
        } => {
            write_node_header(writer, 8, *id);
            write_node_id(writer, *input);
            writer.write_asset_id(*mirror_map_id);
        }
        AnimationNodeDescriptor::Inertialize { id, input, duration } => {
            write_node_header(writer, 9, *id);
            write_node_id(writer, *input);
            writer.write_f32(*duration);
        }
        AnimationNodeDescriptor::IKTwoBone { id, input, config } => {
            write_node_header(writer, 10, *id);
            write_node_id(writer, *input);
            writer.write_u16(config.root_bone);
            writer.write_u16(config.mid_bone);
            writer.write_u16(config.tip_bone);
            write_parameter_id(writer, config.target_parameter);
            write_parameter_id(writer, config.pole_parameter);
            write_parameter_id(writer, config.weight_parameter);
        }
        AnimationNodeDescriptor::IKChain { id, input, config } => {
            write_node_header(writer, 11, *id);
            write_node_id(writer, *input);
            writer.write_u32(config.bone_chain.len() as u32);
            for bone in &config.bone_chain {
                writer.write_u16(*bone);
            }
            write_parameter_id(writer, config.target_parameter);
            write_optional_parameter(writer, config.pole_parameter);
            write_parameter_id(writer, config.weight_parameter);
            write_chain_solver(writer, config.solver);
            writer.write_u8(config.max_iterations);
            writer.write_f32(config.convergence_threshold);
            writer.write_f32(config.soft_reach);
        }
        AnimationNodeDescriptor::LookAt { id, input, config } => {
            write_node_header(writer, 12, *id);
            write_node_id(writer, *input);
            writer.write_u32(config.bone_chain.len() as u32);
            for bone in &config.bone_chain {
                writer.write_u16(*bone);
            }
            writer.write_u32(config.chain_weights.len() as u32);
            for weight in &config.chain_weights {
                writer.write_f32(*weight);
            }
            write_parameter_id(writer, config.target_parameter);
            writer.write_f32(config.clamp_horizontal);
            writer.write_f32(config.clamp_vertical);
            writer.write_f32(config.speed);
        }
        AnimationNodeDescriptor::FootPlacement { id, input, config } => {
            write_node_header(writer, 13, *id);
            write_node_id(writer, *input);
            writer.write_u16(config.left_foot_bone);
            writer.write_u16(config.right_foot_bone);
            write_fixed_bone_chain(writer, config.left_ik_chain);
            write_fixed_bone_chain(writer, config.right_ik_chain);
            writer.write_u16(config.hip_bone);
            writer.write_f32(config.raycast_height);
            writer.write_f32(config.raycast_distance);
            writer.write_f32(config.foot_offset);
            writer.write_f32(config.hip_adjustment_speed);
            writer.write_f32(config.max_correction);
        }
        AnimationNodeDescriptor::FullBodyIK {
            id,
            input,
            effectors,
            bone_settings,
            solver,
        } => {
            write_node_header(writer, 14, *id);
            write_node_id(writer, *input);
            writer.write_u32(effectors.len() as u32);
            for effector in effectors {
                writer.write_u16(effector.bone_index);
                write_parameter_id(writer, effector.target_position_parameter);
                write_parameter_id(writer, effector.target_rotation_parameter);
                writer.write_f32(effector.position_alpha);
                writer.write_f32(effector.rotation_alpha);
                writer.write_f32(effector.strength);
                writer.write_u16(effector.chain_depth);
            }
            writer.write_u32(bone_settings.len() as u32);
            for setting in bone_settings {
                writer.write_u16(setting.bone_index);
                writer.write_f32(setting.rotation_stiffness);
                writer.write_f32(setting.position_stiffness);
                write_vec3(writer, setting.preferred_angles);
                writer.write_bool(setting.use_preferred_angles);
                for limit in [setting.x_limit, setting.y_limit, setting.z_limit] {
                    write_axis_limit(writer, limit);
                }
            }
            writer.write_u8(solver.iterations);
            writer.write_f32(solver.mass_multiplier);
            writer.write_bool(solver.allow_stretch);
            writer.write_f32(solver.max_angle);
            writer.write_f32(solver.over_relaxation);
            write_root_behavior(writer, solver.root_behavior);
        }
        AnimationNodeDescriptor::MotionMatch {
            id,
            database_id,
            config,
        } => {
            write_node_header(writer, 15, *id);
            writer.write_asset_id(*database_id);
            writer.write_f32(config.pose_weight);
            writer.write_f32(config.trajectory_weight);
            writer.write_u8(config.query_rate);
            writer.write_f32(config.inertialize_duration);
            writer.write_f32(config.change_threshold);
            writer.write_bool(config.async_queries);
            write_optional_parameter(writer, config.desired_velocity_parameter);
            write_optional_parameter(writer, config.desired_facing_parameter);
            writer.write_f32(config.steering_half_life);
        }
        AnimationNodeDescriptor::MontageSlot { id, slot, source, mask } => {
            write_node_header(writer, 16, *id);
            writer.write_u32(slot.0);
            write_node_id(writer, *source);
            write_bone_mask(writer, mask.as_ref());
        }
        AnimationNodeDescriptor::RestPose { id } => {
            write_node_header(writer, 17, *id);
        }
    }
}

fn write_node_header(writer: &mut GraphWriter, kind: u8, id: AnimationNodeId) {
    writer.write_u8(kind);
    writer.write_u32(id.0);
}

fn write_node_id(writer: &mut GraphWriter, id: AnimationNodeId) {
    writer.write_u32(id.0);
}

fn write_parameter_id(writer: &mut GraphWriter, id: AnimationParameterId) {
    writer.write_u32(id.0);
}

fn write_clip_source(writer: &mut GraphWriter, clip: crate::AnimationClipSource) {
    writer.write_asset_id(clip.clip_id);
    writer.write_bool(clip.retarget_map.is_some());
    if let Some(map) = clip.retarget_map {
        writer.write_asset_id(map);
    }
}

fn write_optional_parameter(writer: &mut GraphWriter, parameter: Option<AnimationParameterId>) {
    writer.write_bool(parameter.is_some());
    if let Some(parameter) = parameter {
        write_parameter_id(writer, parameter);
    }
}

fn write_bone_mask(writer: &mut GraphWriter, mask: Option<&BoneMask>) {
    writer.write_bool(mask.is_some());
    if let Some(mask) = mask {
        let weights = mask.weights();
        writer.write_u32(weights.len() as u32);
        for weight in weights {
            writer.write_f32(*weight);
        }
    }
}

fn write_vec3(writer: &mut GraphWriter, value: Vec3) {
    writer.write_f32(value.x);
    writer.write_f32(value.y);
    writer.write_f32(value.z);
}

fn write_fixed_bone_chain(writer: &mut GraphWriter, chain: [u16; 3]) {
    for bone in chain {
        writer.write_u16(bone);
    }
}

fn write_chain_solver(writer: &mut GraphWriter, solver: ChainIKSolver) {
    writer.write_u8(match solver {
        ChainIKSolver::Ccd => 0,
        ChainIKSolver::Fabrik => 1,
    });
}

fn write_root_behavior(writer: &mut GraphWriter, behavior: FullBodyIKRootBehavior) {
    writer.write_u8(match behavior {
        FullBodyIKRootBehavior::PrePull => 0,
        FullBodyIKRootBehavior::Pinned => 1,
        FullBodyIKRootBehavior::Free => 2,
    });
}

fn write_axis_limit(writer: &mut GraphWriter, limit: AnimationAxisLimit) {
    match limit {
        AnimationAxisLimit::Free => writer.write_u8(0),
        AnimationAxisLimit::Limited { min, max } => {
            writer.write_u8(1);
            writer.write_f32(min);
            writer.write_f32(max);
        }
        AnimationAxisLimit::Locked => writer.write_u8(2),
    }
}

#[cfg(test)]
#[path = "../../tests/graph/descriptor/encode/mod.rs"]
mod tests;
