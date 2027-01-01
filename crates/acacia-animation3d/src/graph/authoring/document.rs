use acacia_core::engine::ToScript;
use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_graph::{
    GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId, GraphNode, GraphValue, NodeId, VariableId,
};
use acacia_value::Value;

use acacia_animation_core::{
    AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind, AnimationSlotDescriptor,
    AnimationSlotId,
};

use super::keys::AnimationGraphDescriptorKeys as Keys;
use super::values::{ValueResult, axis_range, property, property_error, required_string};

/// The skeleton a graph declares, or nil for a graph that binds to the skeleton
/// of whichever animator plays it.
pub(super) fn skeleton_id(graph: &GraphDocument) -> ValueResult<AssetId> {
    let value = graph
        .settings
        .iter()
        .find_map(|(key, value)| (key.as_str() == Keys::PROPERTY_SKELETON).then_some(value));
    match value {
        None => Ok(AssetId::NIL),
        Some(GraphValue::Asset(asset)) => Ok(asset.asset),
        Some(_) => Err(Box::new(GraphDiagnostic::error(
            "animation3d.skeleton_invalid",
            "Animation Graph settings hold a skeleton that is not an asset reference",
        ))),
    }
}

/// What a valid graph should still have its author look at: no declared
/// skeleton, and blend samples outside the span their axis authors.
pub(super) fn warnings(graph: &GraphDocument, skeleton: AssetId, out: &mut GraphDiagnostics) {
    if skeleton == AssetId::NIL {
        out.push(GraphDiagnostic::warning(
            "animation3d.missing_skeleton",
            "Animation Graph declares no skeleton, so bones cannot be checked against one",
        ));
    }
    for node in &graph.nodes {
        let Some(axes) = sample_axes(node) else {
            continue;
        };
        let Some(GraphValue::List(entries)) = property(node, Keys::PROPERTY_ENTRIES) else {
            continue;
        };
        for (index, entry) in entries.values.iter().enumerate() {
            let GraphValue::Map(entry) = entry else {
                continue;
            };
            let position = match entry.values.get("position") {
                Some(GraphValue::F64(x)) => vec![*x],
                Some(GraphValue::Vec2(position)) => position.to_vec(),
                _ => continue,
            };
            let outside = axes.iter().zip(position).any(|(key, position)| {
                axis_range(node, key).is_ok_and(|[min, max]| {
                    let position = position as f32;
                    position < min || position > max
                })
            });
            if outside {
                out.push(
                    GraphDiagnostic::warning(
                        "animation3d.sample_out_of_range",
                        format!("entry {index} lies outside the blend space range"),
                    )
                    .with_element(GraphElementId::Node(node.id)),
                );
            }
        }
    }
}

fn sample_axes(node: &GraphNode) -> Option<&'static [&'static str]> {
    match node.kind.key.as_str() {
        Keys::NODE_BLEND_SPACE_1D => Some(&[Keys::PROPERTY_RANGE_X]),
        Keys::NODE_BLEND_SPACE_2D => Some(&[Keys::PROPERTY_RANGE_X, Keys::PROPERTY_RANGE_Y]),
        _ => None,
    }
}

pub(super) fn lower_parameters(
    graph: &GraphDocument,
) -> ValueResult<(
    Vec<AnimationParameterDescriptor>,
    HashMap<VariableId, AnimationParameterId>,
)> {
    let mut variables = graph.variables.iter().enumerate().collect::<Vec<_>>();
    variables.sort_by_key(|(index, variable)| (variable.order, *index));
    let mut descriptors = Vec::with_capacity(variables.len());
    let mut ids = HashMap::new();
    for (index, (_, variable)) in variables.into_iter().enumerate() {
        let id = AnimationParameterId(u32::try_from(index + 1).map_err(|_| {
            Box::new(GraphDiagnostic::error(
                "animation3d.too_many_parameters",
                "Animation Graph exceeds the descriptor parameter limit",
            ))
        })?);
        let (kind, default_value) = parameter_default(variable)?;
        ids.insert(variable.id, id);
        descriptors.push(AnimationParameterDescriptor {
            id,
            name: variable.name.clone(),
            kind,
            default_value,
        });
    }
    Ok((descriptors, ids))
}

pub(super) fn lower_slots(
    graph: &GraphDocument,
) -> ValueResult<(Vec<AnimationSlotDescriptor>, HashMap<NodeId, AnimationSlotId>)> {
    let mut slots = Vec::new();
    let mut id_by_name = HashMap::new();
    let mut slot_by_node = HashMap::new();
    for node in &graph.nodes {
        if node.kind.key.as_str() != Keys::NODE_MONTAGE_SLOT {
            continue;
        }
        let name = required_string(node, Keys::PROPERTY_SLOT_NAME)?;
        if name.is_empty() {
            return Err(property_error(
                node,
                Keys::PROPERTY_SLOT_NAME,
                "slot name must not be empty",
            ));
        }
        let id = if let Some(id) = id_by_name.get(&name).copied() {
            id
        } else {
            let id = AnimationSlotId(u32::try_from(slots.len() + 1).map_err(|_| {
                Box::new(GraphDiagnostic::error(
                    "animation3d.too_many_slots",
                    "Animation Graph exceeds the descriptor slot limit",
                ))
            })?);
            id_by_name.insert(name.clone(), id);
            slots.push(AnimationSlotDescriptor { id, name });
            id
        };
        slot_by_node.insert(node.id, id);
    }
    Ok((slots, slot_by_node))
}

fn parameter_default(variable: &acacia_graph::GraphVariable) -> ValueResult<(AnimationParameterKind, Value)> {
    let error = |reason: &str| {
        Box::new(
            GraphDiagnostic::error(
                "animation3d.variable_default",
                format!("variable '{}' {reason}", variable.name),
            )
            .with_element(GraphElementId::Variable(variable.id)),
        )
    };
    let value = match variable.data_type.key.as_str() {
        Keys::TYPE_FLOAT => match variable.default_value.as_ref() {
            Some(GraphValue::F64(value)) if (*value as f32).is_finite() => {
                (AnimationParameterKind::Float, Value::from_f32(*value as f32))
            }
            _ => return Err(error("requires a finite float default value")),
        },
        Keys::TYPE_BOOL => match variable.default_value.as_ref() {
            Some(GraphValue::Bool(value)) => (AnimationParameterKind::Bool, Value::Bool(*value)),
            _ => return Err(error("requires a bool default value")),
        },
        Keys::TYPE_INT => match variable.default_value.as_ref() {
            Some(GraphValue::I64(value)) => {
                let value = i32::try_from(*value).map_err(|_| error("has a default outside i32 range"))?;
                (AnimationParameterKind::Int, Value::Int(i64::from(value)))
            }
            _ => return Err(error("requires an integer default value")),
        },
        Keys::TYPE_TRIGGER => {
            if variable.default_value.is_some() {
                return Err(error("must not have a default value"));
            }
            (AnimationParameterKind::Trigger, Value::Bool(false))
        }
        Keys::TYPE_VEC3 => match variable.default_value.as_ref() {
            Some(GraphValue::Vec3(value)) => {
                let value = glam::Vec3::new(value[0] as f32, value[1] as f32, value[2] as f32);
                if !value.is_finite() {
                    return Err(error("has a vec3 default outside f32 range"));
                }
                (AnimationParameterKind::Vec3, Value::Vec3(value.to_script()))
            }
            _ => return Err(error("requires a vec3 default value")),
        },
        other => {
            return Err(Box::new(
                GraphDiagnostic::error(
                    "animation3d.variable_type",
                    format!(
                        "variable '{}' has unsupported Animation Graph type '{other}'",
                        variable.name
                    ),
                )
                .with_element(GraphElementId::Variable(variable.id)),
            ));
        }
    };
    Ok(value)
}
