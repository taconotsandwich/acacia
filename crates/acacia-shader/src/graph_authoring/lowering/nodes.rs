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
    Arithmetic,
    Custom,
    VertexUV,
    SampleTexture2D,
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
        ShaderGraphDescriptorKeys::NODE_POWER => (NodeKind::Power, fixed(&[PortType::Float; 2], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_MIN => (NodeKind::Min, fixed(&[PortType::Float; 2], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_MAX => (NodeKind::Max, fixed(&[PortType::Float; 2], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_STEP => (NodeKind::Step, fixed(&[PortType::Float; 2], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_ATAN2 => (NodeKind::ATan2, fixed(&[PortType::Float; 2], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_SQRT => (NodeKind::Sqrt, fixed(&[PortType::Float; 1], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_ABS => (NodeKind::Abs, fixed(&[PortType::Float; 1], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_NEGATE => {
            (NodeKind::Negate, fixed(&[PortType::Float; 1], PortType::Float), None)
        }
        ShaderGraphDescriptorKeys::NODE_ONE_MINUS => {
            (NodeKind::OneMinus, fixed(&[PortType::Float; 1], PortType::Float), None)
        }
        ShaderGraphDescriptorKeys::NODE_SATURATE => {
            (NodeKind::Saturate, fixed(&[PortType::Float; 1], PortType::Float), None)
        }
        ShaderGraphDescriptorKeys::NODE_SIN => (NodeKind::Sin, fixed(&[PortType::Float; 1], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_COS => (NodeKind::Cos, fixed(&[PortType::Float; 1], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_TAN => (NodeKind::Tan, fixed(&[PortType::Float; 1], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_ASIN => (NodeKind::ASin, fixed(&[PortType::Float; 1], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_ACOS => (NodeKind::ACos, fixed(&[PortType::Float; 1], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_LERP => (NodeKind::Lerp, fixed(&[PortType::Float; 3], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_CLAMP => (NodeKind::Clamp, fixed(&[PortType::Float; 3], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_SMOOTH_STEP => (
            NodeKind::SmoothStep,
            fixed(&[PortType::Float; 3], PortType::Float),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_DOT => (NodeKind::Dot, fixed(&[PortType::Vec3; 2], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_CROSS => (NodeKind::Cross, fixed(&[PortType::Vec3; 2], PortType::Vec3), None),
        ShaderGraphDescriptorKeys::NODE_NORMALIZE => {
            (NodeKind::Normalize, fixed(&[PortType::Vec3], PortType::Vec3), None)
        }
        ShaderGraphDescriptorKeys::NODE_LENGTH => (NodeKind::Length, fixed(&[PortType::Vec3], PortType::Float), None),
        ShaderGraphDescriptorKeys::NODE_DISTANCE => {
            (NodeKind::Distance, fixed(&[PortType::Vec3; 2], PortType::Float), None)
        }
        ShaderGraphDescriptorKeys::NODE_REFLECT => {
            (NodeKind::Reflect, fixed(&[PortType::Vec3; 2], PortType::Vec3), None)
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
        ShaderGraphDescriptorKeys::NODE_VERTEX_UV => (NodeKind::VertexUV, NodeCategory::VertexUV, None),
        ShaderGraphDescriptorKeys::NODE_SAMPLE_TEXTURE_2D_LOD => (
            NodeKind::Sample2DLod,
            fixed(&[PortType::Texture2D, PortType::Vec2, PortType::Float], PortType::Color),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_SAMPLE_TEXTURE_2D_GRADIENT => (
            NodeKind::Sample2DGradient,
            fixed(
                &[PortType::Texture2D, PortType::Vec2, PortType::Vec2, PortType::Vec2],
                PortType::Color,
            ),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_SAMPLE_TEXTURE_2D_BIAS => (
            NodeKind::Sample2DBias,
            fixed(&[PortType::Texture2D, PortType::Vec2, PortType::Float], PortType::Color),
            None,
        ),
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
        ShaderGraphDescriptorKeys::NODE_TILING_OFFSET => (
            NodeKind::TilingOffset,
            fixed(&[PortType::Vec2; 3], PortType::Vec2),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_ROTATE => (
            NodeKind::Rotate,
            fixed(&[PortType::Vec2, PortType::Vec2, PortType::Float], PortType::Vec2),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_NOISE_PERLIN => (
            NodeKind::NoisePerlin,
            fixed(&[PortType::Vec2, PortType::Float], PortType::Float),
            None,
        ),
        ShaderGraphDescriptorKeys::NODE_CHECKERBOARD => (
            NodeKind::Checkerboard,
            fixed(&[PortType::Vec2, PortType::Float], PortType::Float),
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
        ShaderGraphDescriptorKeys::NODE_REMAP => (NodeKind::Remap, fixed(&[PortType::Float; 5], PortType::Float), None),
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

fn fixed(inputs: &'static [PortType], output: PortType) -> NodeCategory {
    NodeCategory::Fixed { inputs, output }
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
