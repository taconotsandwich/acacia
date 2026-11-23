use crate::graph_authoring::ShaderGraphDescriptorKeys as Keys;
use crate::graph_compiler::PortType;
use acacia_core::TextureColorSpace;
use acacia_graph::{GraphDiagnostic, GraphElementId, GraphVariable};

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
