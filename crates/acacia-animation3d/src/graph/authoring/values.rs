use std::collections::{BTreeMap, HashMap};

use acacia_core::AssetId;
use acacia_graph::{
    DescriptorKey, DescriptorRef, GRAPH_REQUIRED_PROPERTY, GraphDiagnostic, GraphElementId,
    GraphNode, GraphValue, VariableId,
};

use crate::graph::descriptor::AnimationParameterId;
use crate::pose::BoneMask;

use super::keys::AnimationGraphDescriptorKeys as Keys;

pub(super) type ValueResult<T> = Result<T, Box<GraphDiagnostic>>;

pub(super) fn property<'a>(node: &'a GraphNode, key: &str) -> Option<&'a GraphValue> {
    node.properties
        .iter()
        .find_map(|(candidate, value)| (candidate.as_str() == key).then_some(value))
}

pub(super) fn required_asset(node: &GraphNode, key: &str) -> ValueResult<AssetId> {
    value_asset(required_property(node, key)?, node, key)
}

pub(super) fn optional_asset(node: &GraphNode, key: &str) -> ValueResult<Option<AssetId>> {
    property(node, key)
        .filter(|value| !value.is_nil_reference())
        .map(|value| value_asset(value, node, key))
        .transpose()
}

pub(super) fn required_parameter(
    node: &GraphNode,
    key: &str,
    parameters: &HashMap<VariableId, AnimationParameterId>,
) -> ValueResult<AnimationParameterId> {
    value_parameter(required_property(node, key)?, node, key, parameters)
}

pub(super) fn optional_parameter(
    node: &GraphNode,
    key: &str,
    parameters: &HashMap<VariableId, AnimationParameterId>,
) -> ValueResult<Option<AnimationParameterId>> {
    property(node, key)
        .filter(|value| !value.is_nil_reference())
        .map(|value| value_parameter(value, node, key, parameters))
        .transpose()
}

pub(super) fn required_string(node: &GraphNode, key: &str) -> ValueResult<String> {
    value_string(required_property(node, key)?, node, key)
}

pub(super) fn f32_or(node: &GraphNode, key: &str, default: f32) -> ValueResult<f32> {
    property(node, key)
        .map(|value| value_f32(value, node, key))
        .transpose()
        .map(|value| value.unwrap_or(default))
}

pub(super) fn required_u16(node: &GraphNode, key: &str) -> ValueResult<u16> {
    value_u16(required_property(node, key)?, node, key)
}

pub(super) fn u8_or(node: &GraphNode, key: &str, default: u8) -> ValueResult<u8> {
    property(node, key)
        .map(|value| value_u8(value, node, key))
        .transpose()
        .map(|value| value.unwrap_or(default))
}

pub(super) fn bool_or(node: &GraphNode, key: &str, default: bool) -> ValueResult<bool> {
    property(node, key)
        .map(|value| value_bool(value, node, key))
        .transpose()
        .map(|value| value.unwrap_or(default))
}

pub(super) fn string_or(node: &GraphNode, key: &str, default: &str) -> ValueResult<String> {
    property(node, key)
        .map(|value| value_string(value, node, key))
        .transpose()
        .map(|value| value.unwrap_or_else(|| default.to_string()))
}

/// The `[min, max]` span a blend space axis authors, or the default span.
pub(super) fn axis_range(node: &GraphNode, key: &str) -> ValueResult<[f32; 2]> {
    let [min, max] = match property(node, key) {
        None => Keys::RANGE_DEFAULT,
        Some(GraphValue::Vec2(range)) => *range,
        Some(_) => return Err(property_error(node, key, "expected a [min, max] pair")),
    };
    let (min, max) = (min as f32, max as f32);
    if !(min.is_finite() && max.is_finite() && min < max) {
        return Err(property_error(node, key, "minimum must be below maximum"));
    }
    Ok([min, max])
}

pub(super) fn f32_list(node: &GraphNode, key: &str) -> ValueResult<Vec<f32>> {
    optional_list(node, key)?
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(index, value)| value_f32(value, node, &format!("{key}[{index}]")))
        .collect()
}

pub(super) fn u16_list(node: &GraphNode, key: &str) -> ValueResult<Vec<u16>> {
    u16_values(optional_list(node, key)?.unwrap_or_default(), node, key)
}

pub(super) fn required_u16_3(node: &GraphNode, key: &str) -> ValueResult<[u16; 3]> {
    u16_values(required_list(node, key)?, node, key)?
        .try_into()
        .map_err(|_| property_error(node, key, "expected exactly three bone indices"))
}

fn u16_values(values: &[GraphValue], node: &GraphNode, key: &str) -> ValueResult<Vec<u16>> {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| value_u16(value, node, &format!("{key}[{index}]")))
        .collect()
}

pub(super) fn bone_mask(node: &GraphNode, key: &str) -> ValueResult<Option<BoneMask>> {
    let weights = f32_list(node, key)?;
    Ok((!weights.is_empty()).then_some(BoneMask { weights }))
}

pub(super) fn optional_list<'a>(
    node: &'a GraphNode,
    key: &str,
) -> ValueResult<Option<&'a [GraphValue]>> {
    property(node, key)
        .map(|value| value_list(value, node, key))
        .transpose()
}

pub(super) fn required_list<'a>(node: &'a GraphNode, key: &str) -> ValueResult<&'a [GraphValue]> {
    value_list(required_property(node, key)?, node, key)
}

pub(super) fn value_map<'a>(
    value: &'a GraphValue,
    node: &GraphNode,
    path: &str,
) -> ValueResult<&'a BTreeMap<String, GraphValue>> {
    match value {
        GraphValue::Map(map) => Ok(&map.values),
        _ => Err(property_error(node, path, "expected a map")),
    }
}

pub(super) fn map_required<'a>(
    map: &'a BTreeMap<String, GraphValue>,
    field: &str,
    node: &GraphNode,
    path: &str,
) -> ValueResult<&'a GraphValue> {
    map.get(field)
        .ok_or_else(|| property_error(node, path, format!("missing required field '{field}'")))
}

pub(super) fn map_string(
    map: &BTreeMap<String, GraphValue>,
    field: &str,
    node: &GraphNode,
    path: &str,
) -> ValueResult<String> {
    value_string(map_required(map, field, node, path)?, node, path)
}

pub(super) fn map_f32(
    map: &BTreeMap<String, GraphValue>,
    field: &str,
    node: &GraphNode,
    path: &str,
) -> ValueResult<f32> {
    value_f32(map_required(map, field, node, path)?, node, path)
}

pub(super) fn map_u16(
    map: &BTreeMap<String, GraphValue>,
    field: &str,
    node: &GraphNode,
    path: &str,
) -> ValueResult<u16> {
    value_u16(map_required(map, field, node, path)?, node, path)
}

pub(super) fn map_bool(
    map: &BTreeMap<String, GraphValue>,
    field: &str,
    node: &GraphNode,
    path: &str,
) -> ValueResult<bool> {
    value_bool(map_required(map, field, node, path)?, node, path)
}

pub(super) fn map_vec3(
    map: &BTreeMap<String, GraphValue>,
    field: &str,
    node: &GraphNode,
    path: &str,
) -> ValueResult<glam::Vec3> {
    value_vec3(map_required(map, field, node, path)?, node, path)
}

pub(super) fn map_asset(
    map: &BTreeMap<String, GraphValue>,
    field: &str,
    node: &GraphNode,
    path: &str,
) -> ValueResult<AssetId> {
    value_asset(map_required(map, field, node, path)?, node, path)
}

pub(super) fn map_parameter(
    map: &BTreeMap<String, GraphValue>,
    field: &str,
    node: &GraphNode,
    path: &str,
    parameters: &HashMap<VariableId, AnimationParameterId>,
) -> ValueResult<AnimationParameterId> {
    value_parameter(
        map_required(map, field, node, path)?,
        node,
        path,
        parameters,
    )
}

pub(super) fn value_list<'a>(
    value: &'a GraphValue,
    node: &GraphNode,
    path: &str,
) -> ValueResult<&'a [GraphValue]> {
    match value {
        GraphValue::List(list) => Ok(&list.values),
        _ => Err(property_error(node, path, "expected a list")),
    }
}

pub(super) fn value_string(
    value: &GraphValue,
    node: &GraphNode,
    path: &str,
) -> ValueResult<String> {
    match value {
        GraphValue::String(value) => Ok(value.clone()),
        _ => Err(property_error(node, path, "expected a string")),
    }
}

pub(super) fn value_f32(value: &GraphValue, node: &GraphNode, path: &str) -> ValueResult<f32> {
    let GraphValue::F64(value) = value else {
        return Err(property_error(node, path, "expected a float"));
    };
    let narrowed = *value as f32;
    if narrowed.is_finite() {
        Ok(narrowed)
    } else {
        Err(property_error(node, path, "float is outside f32 range"))
    }
}

pub(super) fn value_i64(value: &GraphValue, node: &GraphNode, path: &str) -> ValueResult<i64> {
    match value {
        GraphValue::I64(value) => Ok(*value),
        GraphValue::U64(value) => i64::try_from(*value)
            .map_err(|_| property_error(node, path, "integer is outside i64 range")),
        _ => Err(property_error(node, path, "expected an integer")),
    }
}

pub(super) fn value_u8(value: &GraphValue, node: &GraphNode, path: &str) -> ValueResult<u8> {
    let value = value_i64(value, node, path)?;
    u8::try_from(value).map_err(|_| property_error(node, path, "integer is outside u8 range"))
}

pub(super) fn value_u16(value: &GraphValue, node: &GraphNode, path: &str) -> ValueResult<u16> {
    let value = value_i64(value, node, path)?;
    u16::try_from(value).map_err(|_| property_error(node, path, "integer is outside u16 range"))
}

pub(super) fn value_bool(value: &GraphValue, node: &GraphNode, path: &str) -> ValueResult<bool> {
    match value {
        GraphValue::Bool(value) => Ok(*value),
        _ => Err(property_error(node, path, "expected a bool")),
    }
}

pub(super) fn value_vec3(
    value: &GraphValue,
    node: &GraphNode,
    path: &str,
) -> ValueResult<glam::Vec3> {
    let GraphValue::Vec3(value) = value else {
        return Err(property_error(node, path, "expected a vec3"));
    };
    let value = glam::Vec3::new(value[0] as f32, value[1] as f32, value[2] as f32);
    if value.is_finite() {
        Ok(value)
    } else {
        Err(property_error(node, path, "vec3 is outside f32 range"))
    }
}

pub(super) fn value_asset(
    value: &GraphValue,
    node: &GraphNode,
    path: &str,
) -> ValueResult<AssetId> {
    match value {
        GraphValue::Asset(value) if value.asset != AssetId::NIL => Ok(value.asset),
        GraphValue::Asset(_) => Err(property_error(node, path, "asset id must not be nil")),
        _ => Err(property_error(node, path, "expected an asset reference")),
    }
}

pub(super) fn value_parameter(
    value: &GraphValue,
    node: &GraphNode,
    path: &str,
    parameters: &HashMap<VariableId, AnimationParameterId>,
) -> ValueResult<AnimationParameterId> {
    let GraphValue::Variable(variable) = value else {
        return Err(property_error(node, path, "expected a variable reference"));
    };
    parameters.get(variable).copied().ok_or_else(|| {
        let problem = if variable.is_nil() {
            format!("property '{path}' names no variable")
        } else {
            format!("property '{path}' references unknown variable {variable}")
        };
        node_diagnostic(node, path, "animation3d.parameter_missing", problem)
    })
}

pub(super) fn property_error(
    node: &GraphNode,
    path: &str,
    reason: impl Into<String>,
) -> Box<GraphDiagnostic> {
    node_diagnostic(
        node,
        path,
        "animation3d.property_invalid",
        format!("property '{path}' is invalid: {}", reason.into()),
    )
}

/// An error on `node` that names the property at the root of `path`, so
/// `entries[2].clip` reports the `entries` property.
fn node_diagnostic(
    node: &GraphNode,
    path: &str,
    code: &str,
    message: String,
) -> Box<GraphDiagnostic> {
    let diagnostic =
        GraphDiagnostic::error(code, message).with_element(GraphElementId::Node(node.id));
    let key = path.split_once('[').map_or(path, |(key, _)| key);
    Box::new(match DescriptorKey::new(key) {
        Ok(key) => diagnostic.with_property(DescriptorRef::new(key)),
        Err(_) => diagnostic,
    })
}

/// The value of a required property. A nil reference names nothing, so it
/// counts as unset, and the error carries the code an editor reports it under.
fn required_property<'a>(node: &'a GraphNode, key: &str) -> ValueResult<&'a GraphValue> {
    property(node, key)
        .filter(|value| !value.is_nil_reference())
        .ok_or_else(|| {
            node_diagnostic(
                node,
                key,
                GRAPH_REQUIRED_PROPERTY,
                format!("property '{key}' is required"),
            )
        })
}
