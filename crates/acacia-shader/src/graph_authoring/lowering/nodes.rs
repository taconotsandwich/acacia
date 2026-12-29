use std::collections::HashMap;

use acacia_core::VariableScope;
use acacia_graph::{GraphDiagnostic, GraphDocument, GraphElementId, GraphNode, GraphValue, VariableId, descriptor};

use crate::graph_compiler::validate::validate_mask;
use crate::graph_compiler::{MasterType, NodeKind, PortType};

use super::super::ShaderGraphDescriptorKeys;
use super::defaults::{finite_array2, finite_array3, finite_array4, finite_f32};

#[derive(Clone, Copy)]
pub(super) enum NodeCategory {
    Constant(PortType),
    Parameter(PortType),
    Boundary(PortType),
    Custom,
    Split,
    Fixed {
        inputs: &'static [PortType],
        output: PortType,
    },
    OutputUnlit,
    OutputPbr,
}

pub(super) struct NodePlan {
    pub(super) kind: NodeKind,
    pub(super) category: NodeCategory,
    pub(super) master: Option<MasterType>,
}

pub(super) fn plan_node(
    node: &GraphNode,
    graph: &GraphDocument,
    variable_types: &HashMap<VariableId, PortType>,
) -> Result<NodePlan, Box<GraphDiagnostic>> {
    let key = node.kind.key.as_str();
    if let Some(plan) = super::textures::plan_node(key) {
        return Ok(plan);
    }
    if let Some(plan) = super::boundary::plan_node(node) {
        return plan;
    }
    if let Some(plan) = super::math::plan_node(key) {
        return Ok(plan);
    }
    if let Some(plan) = super::uv_procedural::plan_node(key) {
        return Ok(plan);
    }
    let (kind, category, master) = match key {
        ShaderGraphDescriptorKeys::NODE_CONSTANT_FLOAT => {
            let value = property(node, ShaderGraphDescriptorKeys::PROPERTY_VALUE)
                .and_then(|value| match value {
                    GraphValue::F64(value) => finite_f32(*value),
                    _ => None,
                })
                .ok_or_else(|| value_property_error(node, "expected a finite float value"))?;
            (
                NodeKind::ConstFloat(value),
                NodeCategory::Constant(PortType::Float),
                None,
            )
        }
        ShaderGraphDescriptorKeys::NODE_CONSTANT_VEC2 => {
            let value = property(node, ShaderGraphDescriptorKeys::PROPERTY_VALUE)
                .and_then(|value| match value {
                    GraphValue::Vec2(value) => finite_array2(*value),
                    _ => None,
                })
                .ok_or_else(|| value_property_error(node, "expected a finite vec2 value"))?;
            (NodeKind::ConstVec2(value), NodeCategory::Constant(PortType::Vec2), None)
        }
        ShaderGraphDescriptorKeys::NODE_CONSTANT_VEC3 => {
            let value = property(node, ShaderGraphDescriptorKeys::PROPERTY_VALUE)
                .and_then(|value| match value {
                    GraphValue::Vec3(value) => finite_array3(*value),
                    _ => None,
                })
                .ok_or_else(|| value_property_error(node, "expected a finite vec3 value"))?;
            (NodeKind::ConstVec3(value), NodeCategory::Constant(PortType::Vec3), None)
        }
        ShaderGraphDescriptorKeys::NODE_CONSTANT_VEC4 => {
            let value = property(node, ShaderGraphDescriptorKeys::PROPERTY_VALUE)
                .and_then(|value| match value {
                    GraphValue::Vec4(value) => finite_array4(*value),
                    _ => None,
                })
                .ok_or_else(|| value_property_error(node, "expected a finite vec4 value"))?;
            (NodeKind::ConstVec4(value), NodeCategory::Constant(PortType::Vec4), None)
        }
        ShaderGraphDescriptorKeys::NODE_CONSTANT_COLOR => {
            let value = property(node, ShaderGraphDescriptorKeys::PROPERTY_VALUE)
                .and_then(|value| match value {
                    GraphValue::Color(value) => finite_array4(*value),
                    _ => None,
                })
                .ok_or_else(|| value_property_error(node, "expected a finite color value"))?;
            (
                NodeKind::ConstColor(value),
                NodeCategory::Constant(PortType::Color),
                None,
            )
        }
        ShaderGraphDescriptorKeys::NODE_PARAMETER => {
            let variable_id = match property(node, ShaderGraphDescriptorKeys::PROPERTY_VARIABLE) {
                Some(GraphValue::Variable(variable_id)) => *variable_id,
                _ => {
                    return Err(parameter_property_error(
                        node,
                        "expected a reference to an input parameter variable",
                    ));
                }
            };
            let Some(variable) = graph.variables.iter().find(|variable| variable.id == variable_id) else {
                return Err(Box::new(
                    GraphDiagnostic::error(
                        "shader.parameter_missing",
                        format!("parameter variable {} does not exist", variable_id),
                    )
                    .with_element(GraphElementId::Node(node.id)),
                ));
            };
            if variable.scope != VariableScope::Input {
                return Err(Box::new(
                    GraphDiagnostic::error(
                        "shader.parameter_scope",
                        format!("variable '{}' is not an input parameter", variable.name),
                    )
                    .with_element(GraphElementId::Node(node.id)),
                ));
            }
            let Some(&ty) = variable_types.get(&variable_id) else {
                return Err(Box::new(
                    GraphDiagnostic::error(
                        "shader.parameter_type",
                        format!("variable '{}' has an unsupported parameter type", variable.name),
                    )
                    .with_element(GraphElementId::Node(node.id)),
                ));
            };
            (
                NodeKind::Property(variable.name.clone()),
                NodeCategory::Parameter(ty),
                None,
            )
        }
        ShaderGraphDescriptorKeys::NODE_NORMAL_UNPACK => (
            NodeKind::NormalUnpack,
            fixed(&[PortType::Color, PortType::Float], PortType::Vec3),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_NORMAL_STRENGTH => (
            NodeKind::NormalStrength,
            fixed(&[PortType::Vec3, PortType::Float], PortType::Vec3),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_NORMAL_BLEND => (
            NodeKind::NormalBlend,
            fixed(&[PortType::Vec3, PortType::Vec3], PortType::Vec3),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_TANGENT_TO_WORLD => {
            (NodeKind::TangentToWorld, fixed(&[PortType::Vec3], PortType::Vec3), None)
        }
        ShaderGraphDescriptorKeys::NODE_SPLIT => (NodeKind::Split, NodeCategory::Split, None),
        ShaderGraphDescriptorKeys::NODE_COMBINE => {
            (NodeKind::Combine, fixed(&[PortType::Float; 4], PortType::Vec4), None)
        }
        ShaderGraphDescriptorKeys::NODE_SWIZZLE => {
            let mask = property(node, ShaderGraphDescriptorKeys::PROPERTY_MASK)
                .and_then(|value| match value {
                    GraphValue::String(mask) => Some(mask.clone()),
                    _ => None,
                })
                .filter(|mask| validate_mask(mask).is_ok())
                .ok_or_else(|| {
                    Box::new(property_diagnostic(
                        node,
                        ShaderGraphDescriptorKeys::PROPERTY_MASK,
                        "expected 1-4 channels from xyzw or rgba without mixing the sets",
                    ))
                })?;
            let output = match mask.len() {
                1 => PortType::Float,
                2 => PortType::Vec2,
                3 => PortType::Vec3,
                4 => PortType::Vec4,
                _ => unreachable!("mask is validated"),
            };
            (NodeKind::Swizzle(mask), fixed(&[PortType::Vec4], output), None)
        }
        ShaderGraphDescriptorKeys::NODE_SCREEN_POSITION => (NodeKind::ScreenPosition, fixed(&[], PortType::Vec2), None),
        ShaderGraphDescriptorKeys::NODE_CAMERA_POSITION => (NodeKind::CameraPosition, fixed(&[], PortType::Vec3), None),
        ShaderGraphDescriptorKeys::NODE_WORLD_POSITION => (NodeKind::WorldPosition, fixed(&[], PortType::Vec3), None),
        ShaderGraphDescriptorKeys::NODE_VIEW_DIRECTION => (NodeKind::ViewDirection, fixed(&[], PortType::Vec3), None),
        ShaderGraphDescriptorKeys::NODE_NORMAL_DIRECTION => {
            (NodeKind::NormalDirection, fixed(&[], PortType::Vec3), None)
        }
        ShaderGraphDescriptorKeys::NODE_VERTEX_COLOR => (NodeKind::VertexColor, fixed(&[], PortType::Color), None),
        ShaderGraphDescriptorKeys::NODE_VERTEX_UV => (NodeKind::VertexUV, fixed(&[], PortType::Vec2), None),
        ShaderGraphDescriptorKeys::NODE_COLOR_SPACE_CONVERSION => {
            let mode = property(node, ShaderGraphDescriptorKeys::PROPERTY_MODE)
                .and_then(|value| match value {
                    GraphValue::Enum(key) => match key.as_str() {
                        ShaderGraphDescriptorKeys::COLOR_SPACE_SRGB_TO_LINEAR => Some("srgb_to_linear"),
                        ShaderGraphDescriptorKeys::COLOR_SPACE_LINEAR_TO_SRGB => Some("linear_to_srgb"),
                        ShaderGraphDescriptorKeys::COLOR_SPACE_RGB_TO_HSV => Some("rgb_to_hsv"),
                        ShaderGraphDescriptorKeys::COLOR_SPACE_HSV_TO_RGB => Some("hsv_to_rgb"),
                        _ => None,
                    },
                    _ => None,
                })
                .ok_or_else(|| {
                    Box::new(property_diagnostic(
                        node,
                        ShaderGraphDescriptorKeys::PROPERTY_MODE,
                        "expected a color-space conversion mode",
                    ))
                })?;
            (
                NodeKind::ColorSpaceConversion(mode.to_owned()),
                fixed(&[PortType::Vec3], PortType::Vec3),
                None,
            )
        }
        ShaderGraphDescriptorKeys::NODE_CUSTOM_FUNCTION => return super::custom::plan_node(node),
        ShaderGraphDescriptorKeys::NODE_OUTPUT_UNLIT => {
            (NodeKind::Master, NodeCategory::OutputUnlit, Some(MasterType::Unlit))
        }
        ShaderGraphDescriptorKeys::NODE_OUTPUT_PBR => {
            (NodeKind::Master, NodeCategory::OutputPbr, Some(MasterType::Pbr))
        }
        _ => {
            return Err(Box::new(
                GraphDiagnostic::error(
                    "shader.node_unsupported",
                    format!("unsupported Shader Graph node kind '{}'", node.kind.key),
                )
                .with_element(GraphElementId::Node(node.id)),
            ));
        }
    };
    Ok(NodePlan { kind, category, master })
}

pub(super) fn fixed(inputs: &'static [PortType], output: PortType) -> NodeCategory {
    NodeCategory::Fixed { inputs, output }
}

pub(in crate::graph_authoring) fn property<'a>(node: &'a GraphNode, key: &str) -> Option<&'a GraphValue> {
    node.properties
        .iter()
        .find(|(property, _)| property.as_str() == key)
        .map(|(_, value)| value)
}

fn value_property_error(node: &GraphNode, message: &str) -> Box<GraphDiagnostic> {
    Box::new(property_diagnostic(
        node,
        ShaderGraphDescriptorKeys::PROPERTY_VALUE,
        message,
    ))
}

fn parameter_property_error(node: &GraphNode, message: &str) -> Box<GraphDiagnostic> {
    Box::new(property_diagnostic(
        node,
        ShaderGraphDescriptorKeys::PROPERTY_VARIABLE,
        message,
    ))
}

fn property_diagnostic(node: &GraphNode, key: &str, message: &str) -> GraphDiagnostic {
    let mut diagnostic =
        GraphDiagnostic::error("shader.node_property", message).with_element(GraphElementId::Node(node.id));
    diagnostic.property = Some(descriptor(key).expect("static Shader Graph property key is valid"));
    diagnostic
}
