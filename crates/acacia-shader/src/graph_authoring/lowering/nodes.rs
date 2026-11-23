use std::collections::HashMap;

use acacia_core::{PortDirection, VariableScope};
use acacia_graph::{
    DescriptorRef, GraphDiagnostic, GraphDocument, GraphElementId, GraphNode, GraphValue, VariableId, descriptor,
};

use crate::graph_compiler::{MasterType, NodeKind, PortType};

use super::super::ShaderGraphDescriptorKeys;
use super::defaults::{finite_array2, finite_array3, finite_array4, finite_f32};

#[derive(Clone, Copy)]
pub(super) enum NodeCategory {
    Constant(PortType),
    Parameter(PortType),
    Arithmetic,
    VertexUV,
    SampleTexture2D,
    Fixed {
        inputs: &'static [PortType],
        output: PortType,
    },
    Polymorphic {
        input_count: u32,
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
        ShaderGraphDescriptorKeys::NODE_ADD => (NodeKind::Add, NodeCategory::Arithmetic, None),
        ShaderGraphDescriptorKeys::NODE_SUBTRACT => (NodeKind::Subtract, NodeCategory::Arithmetic, None),
        ShaderGraphDescriptorKeys::NODE_MULTIPLY => (NodeKind::Multiply, NodeCategory::Arithmetic, None),
        ShaderGraphDescriptorKeys::NODE_DIVIDE => (NodeKind::Divide, NodeCategory::Arithmetic, None),
        ShaderGraphDescriptorKeys::NODE_POWER => (NodeKind::Power, NodeCategory::Polymorphic { input_count: 2 }, None),
        ShaderGraphDescriptorKeys::NODE_MIN => (NodeKind::Min, NodeCategory::Polymorphic { input_count: 2 }, None),
        ShaderGraphDescriptorKeys::NODE_MAX => (NodeKind::Max, NodeCategory::Polymorphic { input_count: 2 }, None),
        ShaderGraphDescriptorKeys::NODE_STEP => (NodeKind::Step, NodeCategory::Polymorphic { input_count: 2 }, None),
        ShaderGraphDescriptorKeys::NODE_ATAN2 => (NodeKind::ATan2, NodeCategory::Polymorphic { input_count: 2 }, None),
        ShaderGraphDescriptorKeys::NODE_SQRT => (NodeKind::Sqrt, NodeCategory::Polymorphic { input_count: 1 }, None),
        ShaderGraphDescriptorKeys::NODE_ABS => (NodeKind::Abs, NodeCategory::Polymorphic { input_count: 1 }, None),
        ShaderGraphDescriptorKeys::NODE_NEGATE => {
            (NodeKind::Negate, NodeCategory::Polymorphic { input_count: 1 }, None)
        }
        ShaderGraphDescriptorKeys::NODE_ONE_MINUS => {
            (NodeKind::OneMinus, NodeCategory::Polymorphic { input_count: 1 }, None)
        }
        ShaderGraphDescriptorKeys::NODE_SATURATE => {
            (NodeKind::Saturate, NodeCategory::Polymorphic { input_count: 1 }, None)
        }
        ShaderGraphDescriptorKeys::NODE_SIN => (NodeKind::Sin, NodeCategory::Polymorphic { input_count: 1 }, None),
        ShaderGraphDescriptorKeys::NODE_COS => (NodeKind::Cos, NodeCategory::Polymorphic { input_count: 1 }, None),
        ShaderGraphDescriptorKeys::NODE_TAN => (NodeKind::Tan, NodeCategory::Polymorphic { input_count: 1 }, None),
        ShaderGraphDescriptorKeys::NODE_ASIN => (NodeKind::ASin, NodeCategory::Polymorphic { input_count: 1 }, None),
        ShaderGraphDescriptorKeys::NODE_ACOS => (NodeKind::ACos, NodeCategory::Polymorphic { input_count: 1 }, None),
        ShaderGraphDescriptorKeys::NODE_LERP => (NodeKind::Lerp, NodeCategory::Polymorphic { input_count: 3 }, None),
        ShaderGraphDescriptorKeys::NODE_CLAMP => (NodeKind::Clamp, NodeCategory::Polymorphic { input_count: 3 }, None),
        ShaderGraphDescriptorKeys::NODE_SMOOTH_STEP => {
            (NodeKind::SmoothStep, NodeCategory::Polymorphic { input_count: 3 }, None)
        }
        ShaderGraphDescriptorKeys::NODE_VERTEX_UV => (NodeKind::VertexUV, NodeCategory::VertexUV, None),
        ShaderGraphDescriptorKeys::NODE_SAMPLE_TEXTURE_2D => (NodeKind::Sample2D, NodeCategory::SampleTexture2D, None),
        ShaderGraphDescriptorKeys::NODE_NOISE_SIMPLEX => (
            NodeKind::NoiseSimplex,
            fixed(&[PortType::Vec2, PortType::Float], PortType::Float),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_NOISE_VALUE => (
            NodeKind::NoiseValue,
            fixed(&[PortType::Vec2, PortType::Float], PortType::Float),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_NOISE_VORONOI => (
            NodeKind::NoiseVoronoi,
            fixed(&[PortType::Vec2, PortType::Float], PortType::Float),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_SHAPE_CIRCLE => (
            NodeKind::ShapeCircle,
            fixed(&[PortType::Vec2, PortType::Vec2, PortType::Float], PortType::Float),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_SHAPE_RECT => (
            NodeKind::ShapeRect,
            fixed(&[PortType::Vec2, PortType::Vec2, PortType::Vec2], PortType::Float),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_SHAPE_ROUNDED_RECT => (
            NodeKind::ShapeRoundedRect,
            fixed(
                &[PortType::Vec2, PortType::Vec2, PortType::Vec2, PortType::Float],
                PortType::Float,
            ),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_SHAPE_POLYGON => (
            NodeKind::ShapePolygon,
            fixed(
                &[PortType::Vec2, PortType::Vec2, PortType::Float, PortType::Float],
                PortType::Float,
            ),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_POLAR => (NodeKind::Polar, fixed(&[PortType::Vec2], PortType::Vec2), None),
        ShaderGraphDescriptorKeys::NODE_SPHERIZE => (
            NodeKind::Spherize,
            fixed(&[PortType::Vec2, PortType::Float], PortType::Vec2),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_FLIPBOOK => (
            NodeKind::Flipbook,
            fixed(
                &[PortType::Vec2, PortType::Float, PortType::Float, PortType::Float],
                PortType::Vec2,
            ),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_REMAP => (NodeKind::Remap, NodeCategory::Polymorphic { input_count: 5 }, None),
        ShaderGraphDescriptorKeys::NODE_REFRACT => (
            NodeKind::Refract,
            fixed(&[PortType::Vec3, PortType::Vec3, PortType::Float], PortType::Vec3),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_COLOR_SPACE_CONVERSION => {
            let mode = property(node, ShaderGraphDescriptorKeys::PROPERTY_MODE)
                .and_then(|value| match value {
                    GraphValue::String(value) => Some(value.clone()),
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
                NodeKind::ColorSpaceConversion(mode),
                fixed(&[PortType::Vec3], PortType::Vec3),
                None,
            )
        }
        ShaderGraphDescriptorKeys::NODE_GRADIENT => (
            NodeKind::Gradient,
            fixed(&[PortType::Texture2D, PortType::Float], PortType::Color),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_TEXTURE_SIZE => (
            NodeKind::TextureSize,
            fixed(&[PortType::Texture2D], PortType::Vec2),
            None,
        ),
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

fn fixed(inputs: &'static [PortType], output: PortType) -> NodeCategory {
    NodeCategory::Fixed { inputs, output }
}

#[derive(Clone, Copy)]
pub(super) enum PortExpectation {
    Exact(PortType),
    Numeric,
}

impl PortExpectation {
    pub(super) fn accepts(self, actual: PortType) -> bool {
        match self {
            Self::Exact(expected) => actual == expected,
            Self::Numeric => matches!(
                actual,
                PortType::Float | PortType::Vec2 | PortType::Vec3 | PortType::Vec4 | PortType::Color
            ),
        }
    }
}

pub(super) fn port_semantic(category: NodeCategory, key: &str) -> Option<(PortDirection, u32, PortExpectation)> {
    use PortDirection::{Input, Output};
    use PortExpectation::{Exact, Numeric};

    match category {
        NodeCategory::Constant(ty) if key == constant_output_port(ty) => Some((Output, 0, Exact(ty))),
        NodeCategory::Parameter(ty) if key == ShaderGraphDescriptorKeys::PORT_PARAMETER_VALUE => {
            Some((Output, 0, Exact(ty)))
        }
        NodeCategory::Arithmetic => match key {
            ShaderGraphDescriptorKeys::PORT_ARITHMETIC_A => Some((Input, 0, Numeric)),
            ShaderGraphDescriptorKeys::PORT_ARITHMETIC_B => Some((Input, 1, Numeric)),
            ShaderGraphDescriptorKeys::PORT_ARITHMETIC_RESULT => Some((Output, 0, Numeric)),
            _ => None,
        },
        NodeCategory::VertexUV if key == ShaderGraphDescriptorKeys::PORT_VERTEX_UV_VALUE => {
            Some((Output, 0, Exact(PortType::Vec2)))
        }
        NodeCategory::SampleTexture2D => match key {
            ShaderGraphDescriptorKeys::PORT_SAMPLE_TEXTURE => Some((Input, 0, Exact(PortType::Texture2D))),
            ShaderGraphDescriptorKeys::PORT_SAMPLE_UV => Some((Input, 1, Exact(PortType::Vec2))),
            ShaderGraphDescriptorKeys::PORT_SAMPLE_COLOR => Some((Output, 0, Exact(PortType::Color))),
            _ => None,
        },
        NodeCategory::Fixed { inputs, output } => generic_port_semantic(inputs, output, key),
        NodeCategory::Polymorphic { input_count } => {
            if key == ShaderGraphDescriptorKeys::PORT_OUTPUT {
                Some((Output, 0, Numeric))
            } else {
                generic_input_index(key)
                    .filter(|index| *index < input_count)
                    .map(|index| (Input, index, Numeric))
            }
        }
        NodeCategory::OutputUnlit => match key {
            ShaderGraphDescriptorKeys::PORT_UNLIT_COLOR => Some((Input, 0, Exact(PortType::Color))),
            ShaderGraphDescriptorKeys::PORT_UNLIT_ALPHA => Some((Input, 1, Exact(PortType::Float))),
            _ => None,
        },
        NodeCategory::OutputPbr => match key {
            ShaderGraphDescriptorKeys::PORT_PBR_ALBEDO => Some((Input, 0, Exact(PortType::Color))),
            ShaderGraphDescriptorKeys::PORT_PBR_NORMAL => Some((Input, 1, Exact(PortType::Vec3))),
            ShaderGraphDescriptorKeys::PORT_PBR_METALLIC => Some((Input, 2, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_PBR_ROUGHNESS => Some((Input, 3, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_PBR_EMISSION => Some((Input, 4, Exact(PortType::Color))),
            ShaderGraphDescriptorKeys::PORT_PBR_AO => Some((Input, 5, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_PBR_ALPHA => Some((Input, 6, Exact(PortType::Float))),
            _ => None,
        },
        _ => None,
    }
}

fn generic_port_semantic(
    inputs: &'static [PortType],
    output: PortType,
    key: &str,
) -> Option<(PortDirection, u32, PortExpectation)> {
    if key == ShaderGraphDescriptorKeys::PORT_OUTPUT {
        return Some((PortDirection::Output, 0, PortExpectation::Exact(output)));
    }
    let index = generic_input_index(key)?;
    let expected = *inputs.get(index as usize)?;
    Some((PortDirection::Input, index, PortExpectation::Exact(expected)))
}

fn generic_input_index(key: &str) -> Option<u32> {
    match key {
        ShaderGraphDescriptorKeys::PORT_INPUT_0 => Some(0),
        ShaderGraphDescriptorKeys::PORT_INPUT_1 => Some(1),
        ShaderGraphDescriptorKeys::PORT_INPUT_2 => Some(2),
        ShaderGraphDescriptorKeys::PORT_INPUT_3 => Some(3),
        ShaderGraphDescriptorKeys::PORT_INPUT_4 => Some(4),
        _ => None,
    }
}

fn constant_output_port(ty: PortType) -> &'static str {
    match ty {
        PortType::Float => ShaderGraphDescriptorKeys::PORT_CONSTANT_FLOAT_VALUE,
        PortType::Vec2 => ShaderGraphDescriptorKeys::PORT_CONSTANT_VEC2_VALUE,
        PortType::Vec3 => ShaderGraphDescriptorKeys::PORT_CONSTANT_VEC3_VALUE,
        PortType::Vec4 => ShaderGraphDescriptorKeys::PORT_CONSTANT_VEC4_VALUE,
        PortType::Color => ShaderGraphDescriptorKeys::PORT_CONSTANT_COLOR_VALUE,
        _ => unreachable!("unsupported constant type"),
    }
}

pub(super) fn port_type(reference: &DescriptorRef) -> Option<PortType> {
    match reference.key.as_str() {
        ShaderGraphDescriptorKeys::TYPE_FLOAT => Some(PortType::Float),
        ShaderGraphDescriptorKeys::TYPE_VEC2 => Some(PortType::Vec2),
        ShaderGraphDescriptorKeys::TYPE_VEC3 => Some(PortType::Vec3),
        ShaderGraphDescriptorKeys::TYPE_VEC4 => Some(PortType::Vec4),
        ShaderGraphDescriptorKeys::TYPE_COLOR => Some(PortType::Color),
        ShaderGraphDescriptorKeys::TYPE_TEXTURE_2D => Some(PortType::Texture2D),
        _ => None,
    }
}

pub(super) fn parameter_type_supported(ty: PortType) -> bool {
    matches!(
        ty,
        PortType::Float | PortType::Vec2 | PortType::Vec3 | PortType::Vec4 | PortType::Color | PortType::Texture2D
    )
}

fn property<'a>(node: &'a GraphNode, key: &str) -> Option<&'a GraphValue> {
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
