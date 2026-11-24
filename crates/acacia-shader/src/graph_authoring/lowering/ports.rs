use acacia_core::PortDirection;
use acacia_graph::{DescriptorRef, GraphNode, GraphPort};

use super::super::{ShaderGraphDescriptorKeys, shader_graph_port_is_polymorphic};
use super::nodes::NodeCategory;
use crate::graph_compiler::PortType;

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

pub(super) fn port_semantic(
    category: NodeCategory,
    node: &GraphNode,
    port: &GraphPort,
) -> Option<(PortDirection, u32, PortExpectation)> {
    use PortDirection::{Input, Output};
    use PortExpectation::{Exact, Numeric};

    let key = port.definition.key.as_str();
    let (direction, index, expectation) = match category {
        NodeCategory::Custom => return super::custom::port_semantic(node, port),
        NodeCategory::Constant(ty) if key == constant_output_port(ty) => Some((Output, 0, Exact(ty))),
        NodeCategory::Parameter(ty) if key == ShaderGraphDescriptorKeys::PORT_PARAMETER_VALUE => {
            Some((Output, 0, Exact(ty)))
        }
        NodeCategory::Boundary(ty) => match key {
            super::boundary::PORT_BOUNDARY_INPUT => Some((Input, 0, Exact(ty))),
            super::boundary::PORT_BOUNDARY_OUTPUT => Some((Output, 0, Exact(ty))),
            _ => None,
        },
        NodeCategory::Arithmetic => match key {
            ShaderGraphDescriptorKeys::PORT_ARITHMETIC_A => Some((Input, 0, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_ARITHMETIC_B => Some((Input, 1, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_ARITHMETIC_RESULT => Some((Output, 0, Exact(PortType::Float))),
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
        NodeCategory::Split => match key {
            ShaderGraphDescriptorKeys::PORT_INPUT_0 => Some((Input, 0, Exact(PortType::Vec4))),
            ShaderGraphDescriptorKeys::PORT_SPLIT_R => Some((Output, 0, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_SPLIT_G => Some((Output, 1, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_SPLIT_B => Some((Output, 2, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_SPLIT_A => Some((Output, 3, Exact(PortType::Float))),
            _ => None,
        },
        NodeCategory::Fixed { inputs, output } => generic_port_semantic(inputs, output, key),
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
            ShaderGraphDescriptorKeys::PORT_PBR_CLEARCOAT_FACTOR => Some((Input, 7, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_PBR_CLEARCOAT_ROUGHNESS => Some((Input, 8, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_PBR_CLEARCOAT_NORMAL => Some((Input, 9, Exact(PortType::Vec3))),
            ShaderGraphDescriptorKeys::PORT_PBR_SHEEN_COLOR => Some((Input, 10, Exact(PortType::Color))),
            ShaderGraphDescriptorKeys::PORT_PBR_SHEEN_ROUGHNESS => Some((Input, 11, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_PBR_SPECULAR_FACTOR => Some((Input, 12, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_PBR_SPECULAR_COLOR => Some((Input, 13, Exact(PortType::Color))),
            ShaderGraphDescriptorKeys::PORT_PBR_ANISOTROPY_STRENGTH => Some((Input, 14, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_PBR_ANISOTROPY_ROTATION => Some((Input, 15, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_PBR_ANISOTROPY_DIRECTION => Some((Input, 16, Exact(PortType::Vec2))),
            ShaderGraphDescriptorKeys::PORT_PBR_TRANSMISSION_FACTOR => Some((Input, 17, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_PBR_TRANSMISSION_THICKNESS => Some((Input, 18, Exact(PortType::Float))),
            _ => None,
        },
        _ => None,
    }?;
    let expectation = if shader_graph_port_is_polymorphic(node.kind.key.as_str(), key) {
        Numeric
    } else {
        expectation
    };
    Some((direction, index, expectation))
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

pub(in crate::graph_authoring) fn port_type(reference: &DescriptorRef) -> Option<PortType> {
    match reference.key.as_str() {
        ShaderGraphDescriptorKeys::TYPE_FLOAT => Some(PortType::Float),
        ShaderGraphDescriptorKeys::TYPE_VEC2 => Some(PortType::Vec2),
        ShaderGraphDescriptorKeys::TYPE_VEC3 => Some(PortType::Vec3),
        ShaderGraphDescriptorKeys::TYPE_VEC4 => Some(PortType::Vec4),
        ShaderGraphDescriptorKeys::TYPE_COLOR => Some(PortType::Color),
        ShaderGraphDescriptorKeys::TYPE_INT => Some(PortType::Int),
        ShaderGraphDescriptorKeys::TYPE_UINT => Some(PortType::UInt),
        ShaderGraphDescriptorKeys::TYPE_BOOL => Some(PortType::Bool),
        ShaderGraphDescriptorKeys::TYPE_TEXTURE_2D => Some(PortType::Texture2D),
        _ => None,
    }
}
