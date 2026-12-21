use std::sync::Arc;

use acacia_node::{NodeComponent, NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use super::TextRenderer;

fn with_text_renderer_codecs(mut registration: NodeComponentDescriptor) -> NodeComponentDescriptor {
    registration.deserialize_fn = Arc::new(|world, entity, value| {
        let renderer = TextRenderer::decode_component(value)?;
        crate::engine::validate_text_renderer(&renderer).map_err(|message| NodeError::ComponentDeserialize {
            component: "TextRenderer".to_string(),
            message: message.to_string(),
        })?;
        world.add_component(entity, renderer);
        Ok(())
    });
    registration
}

/// Registers the derived `"acacia.render.TextRenderer"` descriptor with range
/// validation enforced prior to component insertion.
pub fn register_text_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("TextRenderer").is_some() {
        return;
    }
    registry.register_custom(with_text_renderer_codecs(TextRenderer::node_component_registration()));
}

#[cfg(test)]
#[path = "../tests/world_text/descriptor.rs"]
mod tests;
