use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::ComponentTypeId;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use acacia_ui_mount::text_renderer::TextRenderer;

pub fn register_text_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("TextRenderer").is_some() {
        return;
    }
    let deserialize: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let renderer: TextRenderer =
            acacia_binary::from_value(value.clone()).map_err(|error| failure(error.to_string()))?;
        renderer.validate().map_err(failure)?;
        world.add_component(entity, renderer);
        Ok(())
    });
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.ui.TextRenderer").unwrap(),
        "TextRenderer",
        "World Text",
        desc::ComponentCategory::Ui,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Any,
    )
    .with_icon(desc::EditorIcons::DOCUMENT_TEXT);
    descriptor.fields = vec![
        desc::field_descriptor!("Text", "Text", desc::FieldType::String),
        desc::field_descriptor!(
            "Font",
            "Font",
            desc::FieldType::AssetRef {
                asset_type: Some(desc::DescriptorRef::new(
                    desc::DescriptorKey::new("acacia.uitext.font").unwrap()
                )),
            }
        ),
        desc::field_descriptor!("FontSize", "Font Size", desc::FieldType::F32),
        desc::field_descriptor!("Color", "Color", desc::FieldType::Color),
        desc::field_descriptor!("SortingOrder", "Sorting Order", desc::FieldType::I32),
        desc::field_descriptor!("Visible", "Visible", desc::FieldType::Bool),
        desc::field_descriptor!("PixelsPerUnit", "Pixels Per Unit", desc::FieldType::F32),
        desc::field_descriptor!("MaxWidth", "Max Width", desc::FieldType::F32),
    ];
    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        "TextRenderer",
        descriptor,
        ComponentTypeId::of::<TextRenderer>(),
        deserialize,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(
        Arc::new(|world, entity| {
            world
                .get_component::<TextRenderer>(entity)
                .map(|renderer| {
                    acacia_binary::to_value(&*renderer).map_err(|error| failure(error.to_string()))
                })
                .transpose()
        }),
        Some(Arc::new(|| {
            acacia_binary::to_value(TextRenderer::default())
                .map_err(|error| failure(error.to_string()))
        })),
    );
    registry.register_custom(descriptor);
}

fn failure(message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: "TextRenderer".into(),
        message: message.into(),
    }
}

#[cfg(test)]
#[path = "tests/text_renderer_descriptor/mod.rs"]
mod tests;
