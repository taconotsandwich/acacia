use std::collections::HashSet;

use acacia_core::{AssetId, PortDirection};
use acacia_graph::{GraphCompileContext, GraphDiagnostic, GraphElementId, GraphPort, GraphValue, GraphVariable};

use crate::graph_authoring::ShaderGraphDescriptorKeys as Keys;
use crate::graph_compiler::{EdgeIR, NodeId, NodeKind, PortType, PropertyDefault};

#[derive(Clone, Copy, Debug)]
enum DefaultValueError {
    WrongType,
    NotFinite,
    OutOfRange,
    Unsupported,
}

pub(super) fn property_default(
    variable: &GraphVariable,
    ty: PortType,
    context: &mut GraphCompileContext<'_>,
) -> Result<Option<PropertyDefault>, Box<GraphDiagnostic>> {
    let Some(value) = variable.default_value.as_ref() else {
        return Ok(None);
    };

    if ty == PortType::Texture2D {
        let GraphValue::Asset(asset) = value else {
            return Err(Box::new(variable_error(
                variable,
                "shader.parameter_default_type",
                format!(
                    "default for parameter '{}' must be an asset, found {}",
                    variable.name,
                    value_kind(value)
                ),
            )));
        };
        if asset.asset == AssetId::NIL {
            return Ok(None);
        }
        let resolved = context
            .resolve_asset(asset.asset, asset.expected.as_ref())
            .map_err(|error| {
                Box::new(variable_error(
                    variable,
                    "shader.parameter_default_asset",
                    format!(
                        "default asset for parameter '{}' could not be resolved: {error}",
                        variable.name
                    ),
                ))
            })?;
        return Ok(Some(PropertyDefault::Texture2D(resolved)));
    }

    numeric_default(value, ty)
        .map(Some)
        .map_err(|error| Box::new(variable_default_error(variable, ty, value, error)))
}

pub(super) fn port_default(port: &GraphPort, ty: PortType) -> Result<Option<NodeKind>, Box<GraphDiagnostic>> {
    let Some(value) = port.default_value.as_ref() else {
        return Ok(None);
    };
    if port.direction != PortDirection::Input {
        return Err(Box::new(port_error(
            port,
            "shader.port_default_direction",
            "Shader Graph output ports cannot have default values",
        )));
    }
    if ty == PortType::Vec2 && matches!(value, GraphValue::Enum(key) if key.as_str() == Keys::DEFAULT_UV0) {
        return Ok(Some(NodeKind::VertexUV));
    }
    if ty == PortType::Texture2D {
        return Err(Box::new(port_error(
            port,
            "shader.port_default_texture",
            "Texture2D port defaults are unsupported; use an input parameter default",
        )));
    }

    let value = numeric_default(value, ty).map_err(|error| Box::new(port_default_error(port, ty, value, error)))?;
    Ok(Some(match value {
        PropertyDefault::Float(value) => NodeKind::ConstFloat(value),
        PropertyDefault::Vec2(value) => NodeKind::ConstVec2(value),
        PropertyDefault::Vec3(value) => NodeKind::ConstVec3(value),
        PropertyDefault::Vec4(value) => NodeKind::ConstVec4(value),
        PropertyDefault::Color(value) => NodeKind::ConstColor(value),
        PropertyDefault::Int(value) => NodeKind::ConstInt(value),
        PropertyDefault::UInt(value) => NodeKind::ConstUInt(value),
        PropertyDefault::Bool(value) => NodeKind::ConstBool(value),
        PropertyDefault::Texture2D(_) => unreachable!("texture defaults were rejected"),
    }))
}

/// The authored default `value` of a `ty` value, or why it cannot be one.
pub(in crate::graph_authoring) fn checked_default(value: &GraphValue, ty: PortType) -> Result<PropertyDefault, String> {
    numeric_default(value, ty).map_err(|error| default_error(ty, value, error))
}

pub(super) fn authored_nodes_reaching_master(master: NodeId, edges: &[EdgeIR]) -> HashSet<NodeId> {
    let mut reachable = HashSet::from([master]);
    let mut pending = vec![master];
    while let Some(target) = pending.pop() {
        for edge in edges.iter().filter(|edge| edge.target_node == target) {
            if reachable.insert(edge.source_node) {
                pending.push(edge.source_node);
            }
        }
    }
    reachable
}

fn numeric_default(value: &GraphValue, ty: PortType) -> Result<PropertyDefault, DefaultValueError> {
    match (ty, value) {
        (PortType::Float, GraphValue::F64(value)) => finite_f32(*value)
            .map(PropertyDefault::Float)
            .ok_or(DefaultValueError::NotFinite),
        (PortType::Vec2, GraphValue::Vec2(value)) => finite_array2(*value)
            .map(PropertyDefault::Vec2)
            .ok_or(DefaultValueError::NotFinite),
        (PortType::Vec3, GraphValue::Vec3(value)) => finite_array3(*value)
            .map(PropertyDefault::Vec3)
            .ok_or(DefaultValueError::NotFinite),
        (PortType::Vec4, GraphValue::Vec4(value)) => finite_array4(*value)
            .map(PropertyDefault::Vec4)
            .ok_or(DefaultValueError::NotFinite),
        (PortType::Color, GraphValue::Color(value)) => finite_array4(*value)
            .map(PropertyDefault::Color)
            .ok_or(DefaultValueError::NotFinite),
        (PortType::Int, GraphValue::I64(value)) => i32::try_from(*value)
            .map(PropertyDefault::Int)
            .map_err(|_| DefaultValueError::OutOfRange),
        (PortType::UInt, GraphValue::U64(value)) => u32::try_from(*value)
            .map(PropertyDefault::UInt)
            .map_err(|_| DefaultValueError::OutOfRange),
        (PortType::Bool, GraphValue::Bool(value)) => Ok(PropertyDefault::Bool(*value)),
        (
            PortType::Float
            | PortType::Vec2
            | PortType::Vec3
            | PortType::Vec4
            | PortType::Color
            | PortType::Int
            | PortType::UInt
            | PortType::Bool,
            _,
        ) => Err(DefaultValueError::WrongType),
        _ => Err(DefaultValueError::Unsupported),
    }
}

fn variable_default_error(
    variable: &GraphVariable,
    ty: PortType,
    value: &GraphValue,
    error: DefaultValueError,
) -> GraphDiagnostic {
    let code = match error {
        DefaultValueError::NotFinite | DefaultValueError::OutOfRange => "shader.parameter_default_value",
        DefaultValueError::WrongType | DefaultValueError::Unsupported => "shader.parameter_default_type",
    };
    let reason = default_error(ty, value, error);
    variable_error(
        variable,
        code,
        format!("default for parameter '{}' {reason}", variable.name),
    )
}

fn port_default_error(port: &GraphPort, ty: PortType, value: &GraphValue, error: DefaultValueError) -> GraphDiagnostic {
    let code = match error {
        DefaultValueError::NotFinite | DefaultValueError::OutOfRange => "shader.port_default_value",
        DefaultValueError::WrongType | DefaultValueError::Unsupported => "shader.port_default_type",
    };
    let reason = default_error(ty, value, error);
    port_error(port, code, format!("port default {reason}"))
}

fn default_error(ty: PortType, value: &GraphValue, error: DefaultValueError) -> String {
    match error {
        DefaultValueError::WrongType => {
            format!("must be {}, found {}", type_name(ty), value_kind(value))
        }
        DefaultValueError::NotFinite => "must contain values representable as finite f32".to_owned(),
        DefaultValueError::OutOfRange => format!("does not fit in {}", type_name(ty)),
        DefaultValueError::Unsupported => format!("uses unsupported type {}", type_name(ty)),
    }
}

fn variable_error(variable: &GraphVariable, code: &'static str, message: impl Into<String>) -> GraphDiagnostic {
    GraphDiagnostic::error(code, message).with_element(GraphElementId::Variable(variable.id))
}

fn port_error(port: &GraphPort, code: &'static str, message: impl Into<String>) -> GraphDiagnostic {
    GraphDiagnostic::error(code, message).with_element(GraphElementId::Port(port.id))
}

fn type_name(ty: PortType) -> &'static str {
    match ty {
        PortType::Float => "float",
        PortType::Vec2 => "vec2",
        PortType::Vec3 => "vec3",
        PortType::Vec4 => "vec4",
        PortType::Color => "color",
        PortType::Int => "int (i32)",
        PortType::UInt => "uint (u32)",
        PortType::Bool => "bool",
        PortType::Texture2D => "Texture2D",
        _ => "an unsupported Shader Graph type",
    }
}

fn value_kind(value: &GraphValue) -> &'static str {
    match value {
        GraphValue::Bool(_) => "bool",
        GraphValue::I64(_) => "i64",
        GraphValue::U64(_) => "u64",
        GraphValue::F64(_) => "float",
        GraphValue::String(_) => "string",
        GraphValue::Enum(_) => "enum",
        GraphValue::Flags(_) => "flags",
        GraphValue::Vec2(_) => "vec2",
        GraphValue::Vec3(_) => "vec3",
        GraphValue::Vec4(_) => "vec4",
        GraphValue::Color(_) => "color",
        GraphValue::Rect(_) => "rect",
        GraphValue::Asset(_) => "asset",
        GraphValue::Graph(_) => "graph",
        GraphValue::Node(_) => "node",
        GraphValue::Variable(_) => "variable",
        GraphValue::List(_) => "list",
        GraphValue::Map(_) => "map",
        GraphValue::Opaque(_) => "opaque value",
    }
}

pub(super) fn finite_f32(value: f64) -> Option<f32> {
    if !value.is_finite() {
        return None;
    }
    let value = value as f32;
    value.is_finite().then_some(value)
}

pub(super) fn finite_array2(value: [f64; 2]) -> Option<[f32; 2]> {
    Some([finite_f32(value[0])?, finite_f32(value[1])?])
}

pub(super) fn finite_array3(value: [f64; 3]) -> Option<[f32; 3]> {
    Some([finite_f32(value[0])?, finite_f32(value[1])?, finite_f32(value[2])?])
}

pub(super) fn finite_array4(value: [f64; 4]) -> Option<[f32; 4]> {
    Some([
        finite_f32(value[0])?,
        finite_f32(value[1])?,
        finite_f32(value[2])?,
        finite_f32(value[3])?,
    ])
}

#[cfg(test)]
#[path = "../../tests/graph_authoring/lowering/defaults.rs"]
mod tests;
