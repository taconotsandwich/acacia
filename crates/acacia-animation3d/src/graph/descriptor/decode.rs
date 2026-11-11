use acacia_core::AssetId;
use glam::Vec3;
use thiserror::Error;
use uuid::Uuid;

use crate::graph::node::*;
use crate::pose::BoneMask;

use super::{
    ANIMATION_GRAPH_BINARY_V1, ANIMATION_GRAPH_MAGIC, AnimationBlendSpace1DEntry,
    AnimationBlendSpace2DEntry, AnimationChainIKDescriptor, AnimationCompareOp,
    AnimationConditionDescriptor, AnimationFBIKEffectorDescriptor, AnimationGraphDescriptor,
    AnimationLookAtDescriptor, AnimationNodeDescriptor, AnimationNodeId, AnimationParameterDefault,
    AnimationParameterDescriptor, AnimationParameterId, AnimationSlotDescriptor, AnimationSlotId,
    AnimationStateDescriptor, AnimationTransitionDescriptor, AnimationTransitionSourceDescriptor,
    AnimationTwoBoneIKDescriptor,
};

#[derive(Debug, Error)]
pub(crate) enum AnimationGraphDecodeError {
    #[error("animation graph binary is truncated")]
    UnexpectedEof,
    #[error("animation graph binary has invalid magic")]
    InvalidMagic,
    #[error(
        "animation graph binary: unsupported version {0}; expected {ANIMATION_GRAPH_BINARY_V1}"
    )]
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

pub(crate) fn decode_animation_graph_descriptor(
    bytes: &[u8],
) -> Result<AnimationGraphDescriptor, AnimationGraphDecodeError> {
    let mut reader = GraphReader::new(bytes);
    if &reader.read_exact::<4>()? != ANIMATION_GRAPH_MAGIC {
        return Err(AnimationGraphDecodeError::InvalidMagic);
    }
    let version = reader.read_u16()?;
    if version != ANIMATION_GRAPH_BINARY_V1 {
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
        2 | 3 => read_blend_space_node(reader, id, kind)?,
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
        6 | 7 => read_state_control_node(reader, id, kind)?,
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
        10..=14 => read_pose_constraint_node(reader, id, kind)?,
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
        17 => AnimationNodeDescriptor::RestPose { id },
        value => return Err(AnimationGraphDecodeError::UnknownNodeKind(value)),
    })
}

fn read_blend_space_node(
    reader: &mut GraphReader<'_>,
    id: AnimationNodeId,
    kind: u8,
) -> Result<AnimationNodeDescriptor, AnimationGraphDecodeError> {
    Ok(match kind {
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
        value => return Err(AnimationGraphDecodeError::UnknownNodeKind(value)),
    })
}

fn read_state_control_node(
    reader: &mut GraphReader<'_>,
    id: AnimationNodeId,
    kind: u8,
) -> Result<AnimationNodeDescriptor, AnimationGraphDecodeError> {
    Ok(match kind {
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
        value => return Err(AnimationGraphDecodeError::UnknownNodeKind(value)),
    })
}

fn read_pose_constraint_node(
    reader: &mut GraphReader<'_>,
    id: AnimationNodeId,
    kind: u8,
) -> Result<AnimationNodeDescriptor, AnimationGraphDecodeError> {
    Ok(match kind {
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
