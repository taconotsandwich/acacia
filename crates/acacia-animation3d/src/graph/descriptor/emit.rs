use super::*;

pub(super) struct EmitNodeContext<'a> {
    pub(super) slot_by_node: &'a HashMap<AnimationNodeId, u8>,
    pub(super) node_index_by_id: &'a HashMap<AnimationNodeId, u16>,
    /// For each machine, the index range of the nodes each state owns.
    pub(super) state_nodes: &'a HashMap<AnimationNodeId, Vec<std::ops::Range<u16>>>,
    pub(super) slots: &'a HashMap<AnimationSlotId, String>,
    pub(super) parameters: &'a HashMap<AnimationParameterId, ParameterBinding>,
    pub(super) state_offset: &'a mut u32,
    pub(super) clip_references: &'a mut Vec<AssetId>,
}

pub(super) fn emit_node(
    node: &AnimationNodeDescriptor,
    out: u8,
    context: EmitNodeContext<'_>,
) -> Result<GraphNode, DescriptorCompileError> {
    let EmitNodeContext {
        slot_by_node,
        node_index_by_id,
        state_nodes,
        slots,
        parameters,
        state_offset,
        clip_references,
    } = context;
    match node {
        AnimationNodeDescriptor::Clip {
            clip,
            speed_parameter,
            ..
        } => {
            validate_clip(node.id(), *clip)?;
            push_unique_asset(clip_references, clip.clip_id);
            let cursor_offset = alloc_state(state_offset, 4);
            Ok(GraphNode::SampleClip {
                clip: *clip,
                cursor_offset,
                speed_param: speed_parameter
                    .map(|id| resolve_parameter(parameters, id, ParameterKind::Float))
                    .transpose()?,
                out,
            })
        }
        AnimationNodeDescriptor::RestPose { .. } => Ok(GraphNode::RestPose { out }),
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
                validate_clip(node.id(), entry.clip)?;
                push_unique_asset(clip_references, entry.clip.clip_id);
                compiled_entries.push(BlendEntry1D {
                    position: entry.position,
                    clip: entry.clip,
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
                validate_clip(node.id(), entry.clip)?;
                push_unique_asset(clip_references, entry.clip.clip_id);
                compiled_entries.push(BlendEntry2D {
                    position: entry.position,
                    clip: entry.clip,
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
            let compiled_states = compile_states(*id, states, node_index_by_id, &state_nodes[id])?;
            let compiled_transitions =
                compile_transitions(*id, transitions, &compiled_states, parameters)?;
            Ok(GraphNode::StateMachine {
                id: id.0,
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
            state_offset: alloc_state(state_offset, INERTIALIZE_STATE_BYTES),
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
        AnimationNodeDescriptor::IKChain { id, input, config } => {
            if !(0.0..=1.0).contains(&config.soft_reach) {
                return Err(DescriptorCompileError::InvalidNodeInput {
                    node: id.0,
                    reason: "chain IK soft reach must be finite and between zero and one".into(),
                });
            }
            Ok(GraphNode::IKChain {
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
                    soft_reach: config.soft_reach,
                    solver: config.solver,
                },
                out,
            })
        }
        AnimationNodeDescriptor::LookAt { id, input, config } => {
            let state_size = u32::try_from(config.bone_chain.len())
                .ok()
                .and_then(|count| count.checked_mul(LOOK_AT_BONE_STATE_BYTES))
                .ok_or_else(|| DescriptorCompileError::InvalidNodeInput {
                    node: id.0,
                    reason: "look-at bone chain state exceeds the graph state limit".to_string(),
                })?;
            Ok(GraphNode::LookAt {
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
                state_offset: alloc_state(state_offset, state_size),
                out,
            })
        }
        AnimationNodeDescriptor::FootPlacement { input, config, .. } => {
            Ok(GraphNode::FootPlacement {
                input: node_slot(slot_by_node, *input)?,
                config: config.clone(),
                state_offset: alloc_state(state_offset, FOOT_PLACEMENT_STATE_BYTES),
                out,
            })
        }
        AnimationNodeDescriptor::FullBodyIK {
            id,
            input,
            effectors,
            bone_settings,
            solver,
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
                bone_settings: checked_bone_settings(*id, bone_settings)?,
                solver: solver.clone(),
            },
            out,
        }),
        AnimationNodeDescriptor::MotionMatch {
            id,
            database_id,
            config,
        } => {
            if !(config.steering_half_life.is_finite() && config.steering_half_life > 0.0) {
                return Err(DescriptorCompileError::InvalidNodeInput {
                    node: id.0,
                    reason: "motion match steering half-life must be finite and positive"
                        .to_string(),
                });
            }
            let vec3 = |id: Option<AnimationParameterId>| {
                id.map(|id| resolve_parameter(parameters, id, ParameterKind::Vec3))
                    .transpose()
            };
            Ok(GraphNode::MotionMatch {
                db_id: *database_id,
                config: MotionMatchConfig {
                    pose_weight: config.pose_weight,
                    trajectory_weight: config.trajectory_weight,
                    query_rate: config.query_rate,
                    inertialize_duration: config.inertialize_duration,
                    change_threshold: config.change_threshold,
                    async_queries: config.async_queries,
                    desired_velocity_param: vec3(config.desired_velocity_parameter)?,
                    desired_facing_param: vec3(config.desired_facing_parameter)?,
                    steering_half_life: config.steering_half_life,
                },
                state_offset: alloc_state(state_offset, MOTION_MATCH_STATE_BYTES),
                out,
            })
        }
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
    owned: &[std::ops::Range<u16>],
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
        .enumerate()
        .map(|(index, state)| {
            if state.name.trim().is_empty() || !names.insert(state.name.clone()) {
                return Err(DescriptorCompileError::InvalidState {
                    node: node_id.0,
                    state: state.name.clone(),
                });
            }
            let pose = *node_index_by_id
                .get(&state.pose)
                .ok_or(DescriptorCompileError::UnknownNodeId(state.pose.0))?;
            Ok(State {
                name: state.name.clone(),
                pose: Some(pose),
                nodes: owned.get(index).cloned().unwrap_or_default(),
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

/// The solver clamps limited axes with `f32::clamp`, which needs finite bounds
/// in order.
fn checked_bone_settings(
    node: AnimationNodeId,
    settings: &[FBIKBoneSetting],
) -> Result<Vec<FBIKBoneSetting>, DescriptorCompileError> {
    let limits = settings
        .iter()
        .flat_map(|setting| [setting.x_limit, setting.y_limit, setting.z_limit]);
    for limit in limits {
        if let AxisLimit::Limited { min, max } = limit
            && !(min.is_finite() && max.is_finite() && min <= max)
        {
            return Err(DescriptorCompileError::InvalidNodeInput {
                node: node.0,
                reason: format!(
                    "full-body IK axis limit [{min}, {max}] must be finite with min <= max"
                ),
            });
        }
    }
    Ok(settings.to_vec())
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

fn validate_clip(
    node: AnimationNodeId,
    clip: crate::ClipSource,
) -> Result<(), DescriptorCompileError> {
    clip.validate()
        .map_err(|error| DescriptorCompileError::InvalidNodeInput {
            node: node.0,
            reason: error.to_string(),
        })
}
