use std::collections::{BTreeMap, HashMap};

use acacia_graph::{GraphNode, GraphValue, VariableId};

use crate::graph::descriptor::{
    AnimationBlendSpace1DEntry, AnimationBlendSpace2DEntry, AnimationFBIKEffectorDescriptor,
    AnimationParameterId, AnimationStateDescriptor,
};
use crate::graph::node::{AxisLimit, FBIKBoneSetting};

use super::keys::AnimationGraphDescriptorKeys as Keys;
use super::values::*;

/// The clip of a blend entry. A nil retarget map means the entry has none.
fn entry_clip(
    entry: &BTreeMap<String, GraphValue>,
    node: &GraphNode,
    path: &str,
) -> ValueResult<crate::ClipSource> {
    Ok(crate::ClipSource {
        clip_id: map_asset(entry, "clip", node, path)?,
        retarget_map: entry
            .get("retarget_map")
            .filter(|value| !value.is_nil_reference())
            .map(|value| value_asset(value, node, &format!("{path}.retarget_map")))
            .transpose()?,
    })
}

pub(super) fn blend_entries_1d(node: &GraphNode) -> ValueResult<Vec<AnimationBlendSpace1DEntry>> {
    axis_range(node, Keys::PROPERTY_RANGE_X)?;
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
                clip: entry_clip(entry, node, &path)?,
            })
        })
        .collect()
}

pub(super) fn blend_entries_2d(node: &GraphNode) -> ValueResult<Vec<AnimationBlendSpace2DEntry>> {
    axis_range(node, Keys::PROPERTY_RANGE_X)?;
    axis_range(node, Keys::PROPERTY_RANGE_Y)?;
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
                clip: entry_clip(entry, node, &path)?,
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
            let name = map_string(state, "name", node, &path)?;
            if name.is_empty() {
                return Err(property_error(
                    node,
                    Keys::PROPERTY_STATES,
                    "state name must not be empty",
                ));
            }
            Ok(AnimationStateDescriptor {
                name,
                pose: crate::graph::descriptor::AnimationNodeId(0),
                tags,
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
