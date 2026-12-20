use acacia_core::{Asset, AssetId, Color};
use acacia_ecs::Component;
use acacia_node::DescriptorField;
use serde::{Deserialize, Serialize};

/// Binds `TextRenderer.Font` to `FieldType::AssetRef` typed as `acacia.text.font`.
struct FontAssetField;

impl acacia_node::DescriptorFieldGroup for FontAssetField {
    type Value = AssetId;

    fn group_fields(field: &str, _display: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        let font_type = acacia_api_desc::DescriptorRef::new(
            acacia_api_desc::DescriptorKey::new(acacia_text::Font::TYPE_NAME)
                .expect("font asset type name is a valid descriptor key"),
        );
        vec![acacia_api_desc::field_descriptor!(
            field,
            _display,
            acacia_api_desc::FieldType::AssetRef {
                asset_type: Some(font_type),
            },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut acacia_binary::Table) {
        table.insert(field.to_string(), value.encode_field());
    }

    fn decode_group(
        component: &str,
        field: &str,
        table: &acacia_binary::Table,
    ) -> Result<Self::Value, acacia_node::NodeError> {
        match table.get(field) {
            Some(value) => AssetId::decode_field(component, field, value),
            None => Ok(AssetId::NIL),
        }
    }
}

/// Authors an sRGBA [`Color`] as `FieldType::Color`, defaulting to
/// opaque white rather than transparent black.
struct ColorRgbaField;

impl acacia_node::DescriptorFieldGroup for ColorRgbaField {
    type Value = Color;

    fn group_fields(field: &str, _display: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        vec![acacia_api_desc::field_descriptor!(
            field,
            _display,
            acacia_api_desc::FieldType::Color,
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut acacia_binary::Table) {
        table.insert(
            field.to_string(),
            acacia_binary::Value::Array(
                [value.r, value.g, value.b, value.a]
                    .iter()
                    .map(DescriptorField::encode_field)
                    .collect(),
            ),
        );
    }

    fn decode_group(
        component: &str,
        field: &str,
        table: &acacia_binary::Table,
    ) -> Result<Self::Value, acacia_node::NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(Color::WHITE);
        };
        let Some(items) = value.as_array() else {
            return Err(acacia_node::node_component::field_error(
                component,
                field,
                "must be a 4-element color array",
            ));
        };
        if items.len() != 4 {
            return Err(acacia_node::node_component::field_error(
                component,
                field,
                "must have 4 RGBA elements",
            ));
        }
        Ok(Color::new(
            f32::decode_field(component, field, &items[0])?,
            f32::decode_field(component, field, &items[1])?,
            f32::decode_field(component, field, &items[2])?,
            f32::decode_field(component, field, &items[3])?,
        ))
    }
}

mod color_rgba_serde {
    use acacia_core::Color;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(color: &Color, serializer: S) -> Result<S::Ok, S::Error> {
        [color.r, color.g, color.b, color.a].serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Color, D::Error> {
        let [r, g, b, a] = <[f32; 4]>::deserialize(deserializer)?;
        Ok(Color::new(r, g, b, a))
    }
}

/// Standalone text on a node's world plane, without an HTML document.
/// Ordered with 2D renderers and world-space UI canvases by `(sort_layer, sort_order)`.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize, acacia_node::NodeComponent)]
#[serde(rename_all = "PascalCase", deny_unknown_fields, default)]
#[node_component(
    key = "acacia.render.TextRenderer",
    display = "World Text",
    category = Rendering,
    dimension = Any,
    icon = acacia_node::EditorIcons::DOCUMENT_TEXT
)]
#[component(enableable)]
pub struct TextRenderer {
    #[node_component(rename = "Text")]
    pub text: String,
    #[node_component(rename = "Font", group = FontAssetField)]
    pub font: AssetId,
    #[node_component(rename = "FontSize", default = 24.0_f32)]
    pub font_size: f32,
    #[serde(with = "color_rgba_serde")]
    #[node_component(rename = "Color", group = ColorRgbaField)]
    pub color: Color,
    #[node_component(rename = "SortLayer", default = 1_u8)]
    pub sort_layer: u8,
    #[node_component(rename = "SortOrder")]
    pub sort_order: i16,
    #[node_component(rename = "Visible", default = true)]
    pub visible: bool,
    #[node_component(rename = "PixelsPerUnit", default = 100.0_f32)]
    pub pixels_per_unit: f32,
    /// Wrap width in world units, or zero for unbounded lines.
    #[node_component(rename = "MaxWidth")]
    pub max_width: f32,
}

impl Default for TextRenderer {
    fn default() -> Self {
        Self {
            text: String::new(),
            font: AssetId::NIL,
            font_size: 24.0,
            color: Color::WHITE,
            sort_layer: 1,
            sort_order: 0,
            visible: true,
            pixels_per_unit: 100.0,
            max_width: 0.0,
        }
    }
}

impl TextRenderer {
    #[doc(hidden)]
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.font_size.is_finite() || self.font_size <= 0.0 {
            return Err("FontSize must be finite and greater than zero");
        }
        if !self.pixels_per_unit.is_finite() || self.pixels_per_unit <= 0.0 {
            return Err("PixelsPerUnit must be finite and greater than zero");
        }
        if !self.max_width.is_finite() || self.max_width < 0.0 {
            return Err("MaxWidth must be finite and non-negative");
        }
        if [self.color.r, self.color.g, self.color.b, self.color.a]
            .into_iter()
            .any(|value| !value.is_finite() || !(0.0..=1.0).contains(&value))
        {
            return Err("Color must contain finite RGBA values between zero and one");
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/world_text/component.rs"]
mod tests;
