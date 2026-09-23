use std::collections::{BTreeMap, HashMap};

use acacia_graph::{GraphNode, GraphValue, VariableId};

use crate::graph::descriptor::{
    AnimationBlendSpace1DEntry, AnimationBlendSpace2DEntry, AnimationCompareOp,
    AnimationConditionDescriptor, AnimationFBIKEffectorDescriptor, AnimationParameterId,
    AnimationStateDescriptor, AnimationTransitionDescriptor, AnimationTransitionSourceDescriptor,
};
use crate::graph::node::{AxisLimit, FBIKBoneSetting};

use super::keys::AnimationGraphDescriptorKeys as Keys;
use super::values::*;

pub(super) fn blend_entries_1d(node: &GraphNode) -> ValueResult<Vec<AnimationBlendSpace1DEntry>> {
    let Some(values) = optional_list(node, Keys::PROPERTY_ENTRIES)? else {
        return Ok(Vec::new());
    };
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let path = format!("{}[{index}]", Keys::PROPERTY_ENTRIES);
            let entry = value_map(value, node, &path)?;
            Ok(AnimationBlendSpace1DEntry {
                position: map_f32(entry, "position", node, &path)?,
                clip: crate::ClipSource {
                    clip_id: map_asset(entry, "clip", node, &path)?,
                    retarget_map: entry
                        .get("retarget_map")
                        .map(|value| value_asset(value, node, &format!("{path}.retarget_map")))
                        .transpose()?,
                },
            })
        })
        .collect()
}

pub(super) fn blend_entries_2d(node: &GraphNode) -> ValueResult<Vec<AnimationBlendSpace2DEntry>> {
    let Some(values) = optional_list(node, Keys::PROPERTY_ENTRIES)? else {
        return Ok(Vec::new());
    };
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let path = format!("{}[{index}]", Keys::PROPERTY_ENTRIES);
            let entry = value_map(value, node, &path)?;
            let position = map_required(entry, "position", node, &path)?;
            let GraphValue::Vec2(position) = position else {
                return Err(property_error(node, &path, "position must be a vec2"));
            };
            let position = [position[0] as f32, position[1] as f32];
            if !position.iter().all(|value| value.is_finite()) {
                return Err(property_error(node, &path, "position is outside f32 range"));
            }
            Ok(AnimationBlendSpace2DEntry {
                position,
                clip: crate::ClipSource {
                    clip_id: map_asset(entry, "clip", node, &path)?,
                    retarget_map: entry
                        .get("retarget_map")
                        .map(|value| value_asset(value, node, &format!("{path}.retarget_map")))
                        .transpose()?,
                },
            })
        })
        .collect()
}

pub(super) fn states(node: &GraphNode) -> ValueResult<Vec<AnimationStateDescriptor>> {
    required_list(node, Keys::PROPERTY_STATES)?
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let path = format!("{}[{index}]", Keys::PROPERTY_STATES);
            let state = value_map(value, node, &path)?;
            let tags = match state.get("tags") {
                None => Vec::new(),
                Some(value) => value_list(value, node, &path)?
                    .iter()
                    .enumerate()
                    .map(|(tag_index, value)| {
                        value_string(value, node, &format!("{path}.tags[{tag_index}]"))
                    })
                    .collect::<ValueResult<_>>()?,
            };
            Ok(AnimationStateDescriptor {
                name: map_string(state, "name", node, &path)?,
                pose: crate::graph::descriptor::AnimationNodeId(0),
                tags,
            })
        })
        .collect()
}

pub(super) fn transitions(
    node: &GraphNode,
    parameters: &HashMap<VariableId, AnimationParameterId>,
) -> ValueResult<Vec<AnimationTransitionDescriptor>> {
    let Some(values) = optional_list(node, Keys::PROPERTY_TRANSITIONS)? else {
        return Ok(Vec::new());
    };
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let path = format!("{}[{index}]", Keys::PROPERTY_TRANSITIONS);
            let transition = value_map(value, node, &path)?;
            let source = match map_string(transition, "source", node, &path)?.as_str() {
                "any" => AnimationTransitionSourceDescriptor::Any,
                state => AnimationTransitionSourceDescriptor::State(state.to_string()),
            };
            Ok(AnimationTransitionDescriptor {
                source,
                target: map_string(transition, "target", node, &path)?,
                condition: condition(
                    map_required(transition, "condition", node, &path)?,
                    node,
                    &format!("{path}.condition"),
                    parameters,
                )?,
                duration: map_f32(transition, "duration", node, &path)?,
                priority: map_i16(transition, "priority", node, &path)?,
                interruptible: map_bool(transition, "interruptible", node, &path)?,
            })
        })
        .collect()
}

pub(super) fn effectors(
    node: &GraphNode,
    parameters: &HashMap<VariableId, AnimationParameterId>,
) -> ValueResult<Vec<AnimationFBIKEffectorDescriptor>> {
    let Some(values) = optional_list(node, Keys::PROPERTY_EFFECTORS)? else {
        return Ok(Vec::new());
    };
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let path = format!("{}[{index}]", Keys::PROPERTY_EFFECTORS);
            let effector = value_map(value, node, &path)?;
            Ok(AnimationFBIKEffectorDescriptor {
                bone_index: map_u16(effector, "bone_index", node, &path)?,
                target_position_parameter: map_parameter(
                    effector,
                    "target_position_param",
                    node,
                    &path,
                    parameters,
                )?,
                target_rotation_parameter: map_parameter(
                    effector,
                    "target_rotation_param",
                    node,
                    &path,
                    parameters,
                )?,
                position_alpha: map_f32(effector, "position_alpha", node, &path)?,
                rotation_alpha: map_f32(effector, "rotation_alpha", node, &path)?,
                strength: map_f32(effector, "strength", node, &path)?,
                chain_depth: map_u16(effector, "chain_depth", node, &path)?,
            })
        })
        .collect()
}

pub(super) fn bone_settings(node: &GraphNode) -> ValueResult<Vec<FBIKBoneSetting>> {
    let Some(values) = optional_list(node, Keys::PROPERTY_BONE_SETTINGS)? else {
        return Ok(Vec::new());
    };
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let path = format!("{}[{index}]", Keys::PROPERTY_BONE_SETTINGS);
            let setting = value_map(value, node, &path)?;
            Ok(FBIKBoneSetting {
                bone_index: map_u16(setting, "bone_index", node, &path)?,
                rotation_stiffness: map_f32(setting, "rotation_stiffness", node, &path)?,
                position_stiffness: map_f32(setting, "position_stiffness", node, &path)?,
                preferred_angles: map_vec3(setting, "preferred_angles", node, &path)?,
                use_preferred_angles: map_bool(setting, "use_preferred_angles", node, &path)?,
                x_limit: axis_limit(setting, "x_limit", node, &path)?,
                y_limit: axis_limit(setting, "y_limit", node, &path)?,
                z_limit: axis_limit(setting, "z_limit", node, &path)?,
            })
        })
        .collect()
}

/// An optional `{ kind = "free" | "locked" | "limited", min, max }` field of a
/// bone setting; `min` and `max` are degrees. An absent field leaves the axis
/// free.
fn axis_limit(
    setting: &BTreeMap<String, GraphValue>,
    field: &str,
    node: &GraphNode,
    path: &str,
) -> ValueResult<AxisLimit> {
    let Some(value) = setting.get(field) else {
        return Ok(AxisLimit::Free);
    };
    let path = format!("{path}.{field}");
    let limit = value_map(value, node, &path)?;
    match map_string(limit, "kind", node, &path)?.as_str() {
        "free" => Ok(AxisLimit::Free),
        "locked" => Ok(AxisLimit::Locked),
        "limited" => {
            let min = map_f32(limit, "min", node, &path)?;
            let max = map_f32(limit, "max", node, &path)?;
            if min > max {
                return Err(property_error(
                    node,
                    &path,
                    format!("min {min} is greater than max {max}"),
                ));
            }
            Ok(AxisLimit::Limited { min, max })
        }
        kind => Err(property_error(
            node,
            &path,
            format!("unknown axis limit kind '{kind}'; expected free, locked, or limited"),
        )),
    }
}

fn condition(
    value: &GraphValue,
    node: &GraphNode,
    path: &str,
    parameters: &HashMap<VariableId, AnimationParameterId>,
) -> ValueResult<AnimationConditionDescriptor> {
    let fields = value_map(value, node, path)?;
    let kind = map_string(fields, "kind", node, path)?;
    Ok(match kind.as_str() {
        "bool" => AnimationConditionDescriptor::Bool {
            parameter: map_parameter(fields, "parameter", node, path, parameters)?,
            expected: map_bool(fields, "expected", node, path)?,
        },
        "float" => AnimationConditionDescriptor::Float {
            parameter: map_parameter(fields, "parameter", node, path, parameters)?,
            op: compare_op(&map_string(fields, "op", node, path)?).ok_or_else(|| {
                property_error(node, path, "compare op must be >, <, >=, <=, ==, or !=")
            })?,
            threshold: map_f32(fields, "threshold", node, path)?,
        },
        "int" => {
            let raw = value_i64(map_required(fields, "threshold", node, path)?, node, path)?;
            AnimationConditionDescriptor::Int {
                parameter: map_parameter(fields, "parameter", node, path, parameters)?,
                op: compare_op(&map_string(fields, "op", node, path)?).ok_or_else(|| {
                    property_error(node, path, "compare op must be >, <, >=, <=, ==, or !=")
                })?,
                threshold: i32::try_from(raw).map_err(|_| {
                    property_error(node, path, "integer threshold is outside i32 range")
                })?,
            }
        }
        "trigger" => AnimationConditionDescriptor::Trigger {
            parameter: map_parameter(fields, "parameter", node, path, parameters)?,
        },
        "clip_ended" => AnimationConditionDescriptor::ClipEnded,
        "and" | "or" => {
            let children = value_list(map_required(fields, "children", node, path)?, node, path)?
                .iter()
                .enumerate()
                .map(|(index, child)| {
                    condition(
                        child,
                        node,
                        &format!("{path}.children[{index}]"),
                        parameters,
                    )
                })
                .collect::<ValueResult<Vec<_>>>()?;
            if kind == "and" {
                AnimationConditionDescriptor::And(children)
            } else {
                AnimationConditionDescriptor::Or(children)
            }
        }
        "not" => AnimationConditionDescriptor::Not(Box::new(condition(
            map_required(fields, "child", node, path)?,
            node,
            &format!("{path}.child"),
            parameters,
        )?)),
        _ => {
            return Err(property_error(
                node,
                path,
                format!("unknown transition condition kind '{kind}'"),
            ));
        }
    })
}

fn compare_op(value: &str) -> Option<AnimationCompareOp> {
    match value {
        ">" => Some(AnimationCompareOp::Greater),
        "<" => Some(AnimationCompareOp::Less),
        ">=" => Some(AnimationCompareOp::GreaterOrEqual),
        "<=" => Some(AnimationCompareOp::LessOrEqual),
        "==" => Some(AnimationCompareOp::Equal),
        "!=" => Some(AnimationCompareOp::NotEqual),
        _ => None,
    }
}
