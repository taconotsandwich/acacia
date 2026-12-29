use crate::graph_authoring::ShaderGraphDescriptorKeys as Keys;
use crate::graph_compiler::{NodeKind, PortType};
use acacia_core::{TextureColorSpace, TextureWrapMode};
use acacia_graph::{GraphDiagnostic, GraphElementId, GraphVariable};

use super::nodes::{NodePlan, fixed};

/// Plans a node that reads a Texture2D, or returns `None` for any other kind.
pub(super) fn plan_node(key: &str) -> Option<NodePlan> {
    let (kind, category) = match key {
        Keys::NODE_SAMPLE_TEXTURE_2D => (
            NodeKind::Sample2D,
            fixed(&[PortType::Texture2D, PortType::Vec2], PortType::Color),
        ),
        Keys::NODE_SAMPLE_TEXTURE_2D_LOD => (
            NodeKind::Sample2DLod,
            fixed(&[PortType::Texture2D, PortType::Vec2, PortType::Float], PortType::Color),
        ),
        Keys::NODE_SAMPLE_TEXTURE_2D_GRADIENT => (
            NodeKind::Sample2DGradient,
            fixed(
                &[PortType::Texture2D, PortType::Vec2, PortType::Vec2, PortType::Vec2],
                PortType::Color,
            ),
        ),
        Keys::NODE_SAMPLE_TEXTURE_2D_BIAS => (
            NodeKind::Sample2DBias,
            fixed(&[PortType::Texture2D, PortType::Vec2, PortType::Float], PortType::Color),
        ),
        Keys::NODE_SAMPLE_RAMP => (
            NodeKind::SampleRamp,
            fixed(&[PortType::Texture2D, PortType::Float], PortType::Color),
        ),
        Keys::NODE_TEXTURE_SIZE => (NodeKind::TextureSize, fixed(&[PortType::Texture2D], PortType::Vec2)),
        _ => return None,
    };
    Some(NodePlan {
        kind,
        category,
        master: None,
    })
}

pub(super) fn color_space(variable: &GraphVariable, ty: PortType) -> Result<TextureColorSpace, Box<GraphDiagnostic>> {
    let Some(value) = variable.extensions.get(Keys::TEXTURE_COLOR_SPACE) else {
        return Ok(TextureColorSpace::Srgb);
    };
    let error = |message: &str| {
        Box::new(
            GraphDiagnostic::error("shader.texture_color_space", message)
                .with_element(GraphElementId::Variable(variable.id)),
        )
    };
    if ty != PortType::Texture2D {
        return Err(error(
            "texture colour space can only be declared on Texture2D parameters",
        ));
    }
    match value.as_str() {
        Some("srgb") => Ok(TextureColorSpace::Srgb),
        Some("linear") => Ok(TextureColorSpace::Linear),
        _ => Err(error("texture colour space must be 'srgb' or 'linear'")),
    }
}

pub(super) fn wrap_mode(variable: &GraphVariable, ty: PortType) -> Result<TextureWrapMode, Box<GraphDiagnostic>> {
    let Some(value) = variable.extensions.get(Keys::TEXTURE_WRAP) else {
        return Ok(TextureWrapMode::Repeat);
    };
    let error = |message: &str| {
        Box::new(
            GraphDiagnostic::error("shader.texture_wrap", message).with_element(GraphElementId::Variable(variable.id)),
        )
    };
    if ty != PortType::Texture2D {
        return Err(error("texture wrap mode can only be declared on Texture2D parameters"));
    }
    match value.as_str() {
        Some("repeat") => Ok(TextureWrapMode::Repeat),
        Some("clamp") => Ok(TextureWrapMode::Clamp),
        Some("mirror") => Ok(TextureWrapMode::Mirror),
        _ => Err(error("texture wrap mode must be 'repeat', 'clamp', or 'mirror'")),
    }
}
