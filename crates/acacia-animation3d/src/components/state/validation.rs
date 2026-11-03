use super::*;
use crate::components::parameter_overrides;
use crate::graph::node::{GraphNode, STATE_MACHINE_PLAYED_TRANSITION};
use crate::montage::MontagePhase;
use crate::pose::PoseBuffer;

fn require(valid: bool, message: &str) -> Result<(), AnimationStateError> {
    if valid {
        Ok(())
    } else {
        Err(AnimationStateError::Invalid(message.into()))
    }
}

/// The `N` bytes at `offset`, if the blob holds them.
fn field<const N: usize>(bytes: &[u8], offset: usize) -> Option<[u8; N]> {
    bytes.get(offset..offset.checked_add(N)?)?.try_into().ok()
}

pub(super) fn validate(
    state: &AnimatorState,
    graph: &AnimationGraph,
) -> Result<(), AnimationStateError> {
    require(
        state.version == AnimatorState::VERSION,
        "unsupported snapshot version",
    )?;
    require(
        state.state.len() == graph.state_size as usize,
        "graph state size mismatch",
    )?;
    require(state.speed.is_finite(), "non-finite playback speed")?;
    let params = &state.parameters;
    let layout = &graph.parameter_layout;
    require(
        params.floats.len() == layout.float_count() as usize
            && params.bools.len() == layout.bool_count() as usize
            && params.ints.len() == layout.int_count() as usize
            && params.triggers.len() == layout.trigger_count() as usize
            && params.vec3s.len() == layout.vec3_count() as usize,
        "parameter layout mismatch",
    )?;
    require(
        params.floats.iter().all(|v| v.is_finite()) && params.vec3s.iter().all(|v| v.is_finite()),
        "non-finite animation parameter",
    )?;
    require(state.playbacks.is_valid(), "invalid playback table")?;
    for channel in state.runtime.state_machine_channels.values() {
        require(
            channel.is_valid()
                && channel
                    .handles()
                    .all(|handle| handle.is_valid() && handle.id() < state.playbacks.next_id()),
            "invalid play channel",
        )?;
    }
    let mut handles = std::collections::HashSet::new();
    for montage in state.montages.values() {
        require(
            state.playbacks.is_running(montage.handle)
                && matches!(montage.phase, MontagePhase::BlendIn | MontagePhase::Playing),
            "active montage without a running playback",
        )?;
        validate_montage(montage, state, &mut handles)?;
    }
    for outgoing in &state.outgoing_montages {
        require(
            !state.playbacks.is_running(outgoing.instance.handle)
                && outgoing.instance.phase == MontagePhase::BlendOut,
            "outgoing montage still holds authority",
        )?;
        validate_montage(&outgoing.instance, state, &mut handles)?;
    }
    require(
        parameter_overrides::is_valid(&state.parameter_overrides),
        "invalid parameter override",
    )?;
    validate_blob(&state.state, graph)?;
    validate_runtime(&state.runtime, graph, None)
}

fn validate_montage(
    montage: &MontageInstance,
    state: &AnimatorState,
    handles: &mut std::collections::HashSet<u64>,
) -> Result<(), AnimationStateError> {
    let handle = montage.handle.id();
    require(
        handle != 0 && handle < state.playbacks.next_id() && handles.insert(handle),
        "invalid or duplicate montage handle",
    )?;
    require(
        montage.cursor.is_finite()
            && montage.speed.is_finite()
            && montage.blend_weight.is_finite()
            && (0.0..=1.0).contains(&montage.blend_weight)
            && montage.blend_elapsed.is_finite()
            && montage.blend_elapsed >= 0.0
            && (0.0..=1.0).contains(&montage.blend_out_from),
        "invalid montage timing or weight",
    )?;
    require(
        (montage.current_section as usize) < montage.section_links.len()
            && montage
                .section_links
                .iter()
                .flatten()
                .all(|section| (*section as usize) < montage.section_links.len()),
        "invalid montage section link",
    )
}

fn validate_blob(bytes: &[u8], graph: &AnimationGraph) -> Result<(), AnimationStateError> {
    let float = |offset: usize| -> Result<(), AnimationStateError> {
        let value = bytes
            .get(offset..offset.saturating_add(4))
            .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
            .map(f32::from_le_bytes);
        require(
            value.is_some_and(f32::is_finite),
            "invalid graph cursor or procedural state",
        )
    };
    for node in &graph.nodes {
        match node {
            GraphNode::SampleClip { cursor_offset, .. } => float(*cursor_offset as usize)?,
            GraphNode::BlendSpace1D { entries, .. } => {
                for entry in entries {
                    float(entry.cursor_offset as usize)?;
                }
            }
            GraphNode::BlendSpace2D { entries, .. } => {
                for entry in entries {
                    float(entry.cursor_offset as usize)?;
                }
            }
            GraphNode::StateMachine {
                state_offset,
                states,
                transitions,
                ..
            } => {
                let offset = *state_offset as usize;
                let index =
                    |relative: usize| field(bytes, offset + relative).map(u16::from_le_bytes);
                for relative in [0, 2, 4] {
                    require(
                        index(relative).is_some_and(|index| {
                            index == u16::MAX || (index as usize) < states.len()
                        }),
                        "invalid state-machine state index",
                    )?;
                }
                float(offset + 6)?;
                float(offset + 10)?;
                // The active transition is read only while one runs, so the
                // spawn blob and a settled machine may hold any index.
                let target = index(4).unwrap_or(u16::MAX);
                let duration = field(bytes, offset + 10).map_or(0.0, f32::from_le_bytes);
                if target != u16::MAX && (target as usize) < states.len() && duration > 0.0 {
                    require(
                        index(14).is_some_and(|active| {
                            active == STATE_MACHINE_PLAYED_TRANSITION
                                || transitions
                                    .get(active as usize)
                                    .is_some_and(|transition| transition.target == target)
                        }),
                        "invalid state-machine active transition",
                    )?;
                }
            }
            GraphNode::MotionMatch { state_offset, .. } => float(*state_offset as usize + 2)?,
            GraphNode::LookAt {
                state_offset,
                config,
                ..
            } => {
                for i in 0..config.bone_chain.len() * 4 {
                    float(*state_offset as usize + i * 4)?;
                }
            }
            GraphNode::FootPlacement { state_offset, .. } => float(*state_offset as usize)?,
            _ => {}
        }
    }
    Ok(())
}

fn pose_valid(pose: &PoseBuffer, count: Option<usize>) -> bool {
    pose.transforms.len() <= u16::MAX as usize
        && count.is_none_or(|count| pose.transforms.len() == count)
        && pose.transforms.iter().all(|bone| {
            bone.translation.is_finite()
                && bone.scale.is_finite()
                && bone.rotation.is_finite()
                && (bone.rotation.length_squared() - 1.0).abs() < 0.001
        })
}

pub(super) fn validate_runtime(
    runtime: &GraphRuntimeState,
    graph: &AnimationGraph,
    bone_count: Option<u16>,
) -> Result<(), AnimationStateError> {
    if let Some(bones) = &runtime.pose_bones {
        require(
            bones.len() <= u16::MAX as usize
                && bones.windows(2).all(|pair| pair[0] < pair[1])
                && bone_count.is_none_or(|count| bones.iter().all(|bone| *bone < count)),
            "invalid compact pose bone mapping",
        )?;
    }
    let count = runtime
        .pose_bones
        .as_ref()
        .map(Vec::len)
        .or(bone_count.map(usize::from));
    require(
        runtime
            .previous_output_pose
            .as_ref()
            .is_none_or(|pose| pose_valid(pose, count))
            && runtime
                .previous_previous_output_pose
                .as_ref()
                .is_none_or(|pose| pose_valid(pose, count))
            && runtime
                .previous_entity_global
                .is_none_or(|matrix| matrix.is_finite()),
        "invalid previous pose or entity transform",
    )?;
    for (offset, pose) in &runtime.state_machine_transition_poses {
        require(
            graph.nodes.iter().any(|node| {
                matches!(node,
            GraphNode::StateMachine { state_offset, .. } if state_offset == offset)
            }) && pose_valid(pose, count),
            "invalid state-machine transition pose",
        )?;
    }
    for (offset, request) in &runtime.pending_motion_queries {
        require(request.is_valid() && graph.nodes.iter().any(|node| matches!(node,
            GraphNode::MotionMatch { state_offset, db_id, .. } if state_offset == offset && *db_id == request.database_id)),
            "invalid pending motion-matching query")?;
    }
    for (offset, delta) in &runtime.state_machine_transition_deltas {
        require(
            graph.nodes.iter().any(|node| {
                matches!(node,
            GraphNode::StateMachine { state_offset, .. } if state_offset == offset)
            }) && delta.translation.is_finite()
                && delta.rotation.is_finite()
                && (delta.rotation.length_squared() - 1.0).abs() < 0.001,
            "invalid transition root motion",
        )?;
    }
    for (states, motion) in [
        (&runtime.inertializers, false),
        (&runtime.motion_match_inertializers, true),
    ] {
        for (offset, state) in states {
            require(
                graph.nodes.iter().any(|node| match node {
                    GraphNode::Inertialize { state_offset, .. } if !motion => {
                        state_offset == offset
                    }
                    GraphNode::MotionMatch { state_offset, .. } if motion => state_offset == offset,
                    _ => false,
                }),
                "procedural state references a different graph node",
            )?;
            let inertial = &state.inertialization;
            require(
                inertial.duration.is_finite()
                    && inertial.duration >= 0.0
                    && inertial.remaining_time.is_finite()
                    && inertial.remaining_time >= 0.0
                    && inertial.remaining_time <= inertial.duration
                    && inertial.bones.len() <= u16::MAX as usize
                    && count.is_none_or(|count| inertial.bones.len() == count)
                    && state
                        .previous_target
                        .as_ref()
                        .is_none_or(|pose| pose_valid(pose, Some(inertial.bones.len())))
                    && inertial.bones.iter().all(|bone| {
                        bone.translation_offset.is_finite()
                            && bone.translation_velocity.is_finite()
                            && bone.rotation_offset.is_finite()
                            && bone.rotation_velocity.is_finite()
                            && bone.scale_offset.is_finite()
                            && bone.scale_velocity.is_finite()
                    }),
                "invalid inertialization state",
            )?;
        }
    }
    Ok(())
}
