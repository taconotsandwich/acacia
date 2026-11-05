use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_graph::{
    GraphDiagnostic, GraphDocument, GraphElementId, GraphNode, GraphValue, NodeId, VariableId,
};

use crate::graph::descriptor::{
    AnimationParameterDefault, AnimationParameterDescriptor, AnimationParameterId,
    AnimationSlotDescriptor, AnimationSlotId,
};

use super::keys::AnimationGraphDescriptorKeys as Keys;
use super::values::{ValueResult, required_string};

pub(super) fn skeleton_id(graph: &GraphDocument) -> ValueResult<AssetId> {
    let value = graph
        .settings
        .iter()
        .find_map(|(key, value)| (key.as_str() == Keys::PROPERTY_SKELETON).then_some(value));
    match value {
        Some(GraphValue::Asset(asset)) if asset.asset != AssetId::NIL => Ok(asset.asset),
        _ => Err(Box::new(GraphDiagnostic::error(
            "animation3d.missing_skeleton",
            "Animation Graph settings require a non-nil skeleton asset",
        ))),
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
        let default_value = parameter_default(variable)?;
        ids.insert(variable.id, id);
        descriptors.push(AnimationParameterDescriptor {
            id,
            name: variable.name.clone(),
            default_value,
        });
    }
    Ok((descriptors, ids))
}

pub(super) fn lower_slots(
    graph: &GraphDocument,
) -> ValueResult<(
    Vec<AnimationSlotDescriptor>,
    HashMap<NodeId, AnimationSlotId>,
)> {
    let mut slots = Vec::new();
    let mut id_by_name = HashMap::new();
    let mut slot_by_node = HashMap::new();
    for node in &graph.nodes {
        if node.kind.key.as_str() != Keys::NODE_MONTAGE_SLOT {
            continue;
        }
        let name = required_string(node, Keys::PROPERTY_SLOT_NAME)?;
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

pub(super) fn node_version_error(node: &GraphNode) -> Box<GraphDiagnostic> {
    Box::new(
        GraphDiagnostic::error(
            "animation3d.node_version",
            format!(
                "node kind '{}' version {} is unsupported; expected version 1",
                node.kind.key, node.kind_version
            ),
        )
        .with_element(GraphElementId::Node(node.id)),
    )
}

fn parameter_default(
    variable: &acacia_graph::GraphVariable,
) -> ValueResult<AnimationParameterDefault> {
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
                AnimationParameterDefault::Float(*value as f32)
            }
            _ => return Err(error("requires a finite float default value")),
        },
        Keys::TYPE_BOOL => match variable.default_value.as_ref() {
            Some(GraphValue::Bool(value)) => AnimationParameterDefault::Bool(*value),
            _ => return Err(error("requires a bool default value")),
        },
        Keys::TYPE_INT => match variable.default_value.as_ref() {
            Some(GraphValue::I64(value)) => AnimationParameterDefault::Int(
                i32::try_from(*value).map_err(|_| error("has a default outside i32 range"))?,
            ),
            _ => return Err(error("requires an integer default value")),
        },
        Keys::TYPE_TRIGGER => {
            if variable.default_value.is_some() {
                return Err(error("must not have a default value"));
            }
            AnimationParameterDefault::Trigger
        }
        Keys::TYPE_VEC3 => match variable.default_value.as_ref() {
            Some(GraphValue::Vec3(value)) => {
                let value = glam::Vec3::new(value[0] as f32, value[1] as f32, value[2] as f32);
                if !value.is_finite() {
                    return Err(error("has a vec3 default outside f32 range"));
                }
                AnimationParameterDefault::Vec3(value)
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
