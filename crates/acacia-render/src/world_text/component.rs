use acacia_app::{SortLayer, SortOrder};
use acacia_core::{Asset, AssetId, AssetRef, Color};
use acacia_ecs::Component;
use acacia_node::DescriptorField;
use acacia_text::Font;
use serde::{Deserialize, Serialize};

/// Binds `TextRenderer.Font` to `FieldType::AssetRef` typed as `acacia.text.font`.
struct FontAssetField;

impl acacia_node::DescriptorFieldGroup for FontAssetField {
    type Value = AssetId;

    fn group_fields(field: &str, _display: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        let font_type = acacia_api_desc::DescriptorRef::new(
            acacia_api_desc::DescriptorKey::new(Font::TYPE_NAME)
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

mod color_rgba_serde {
    use acacia_core::Color;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(color: &Color, serializer: S) -> Result<S::Ok, S::Error> {
        [color.r(), color.g(), color.b(), color.a()].serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Color, D::Error> {
        let [r, g, b, a] = <[f32; 4]>::deserialize(deserializer)?;
        Color::try_new(r, g, b, a).ok_or_else(|| serde::de::Error::custom("color channels must lie in 0..=1"))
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
    pub(crate) text: String,
    #[node_component(rename = "Font", group = FontAssetField)]
    pub(crate) font: AssetId,
    #[node_component(rename = "FontSize", default = 24.0_f32)]
    pub(crate) font_size: f32,
    #[serde(with = "color_rgba_serde")]
    #[node_component(rename = "Color")]
    pub(crate) color: Color,
    #[node_component(rename = "SortLayer", default = SortLayer::new(1))]
    pub(crate) sort_layer: SortLayer,
    #[node_component(rename = "SortOrder")]
    pub(crate) sort_order: SortOrder,
    #[node_component(rename = "Visible", default = true)]
    pub(crate) visible: bool,
    #[node_component(rename = "PixelsPerUnit", default = 100.0_f32)]
    pub(crate) pixels_per_unit: f32,
    /// Wrap width in world units, or zero for unbounded lines.
    #[node_component(rename = "MaxWidth")]
    pub(crate) max_width: f32,
    /// How glyphs are rasterized into the shared glyph atlas and placed on the world plane.
    #[serde(default = "super::pixel_grid::default_raster_mode")]
    #[node_component(rename = "RasterMode", group = super::pixel_grid::RasterModeKey)]
    pub(crate) raster_mode: acacia_text::GlyphRasterMode,
}

impl Default for TextRenderer {
    fn default() -> Self {
        Self {
            text: String::new(),
            font: AssetId::NIL,
            font_size: 24.0,
            color: Color::WHITE,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            visible: true,
            pixels_per_unit: 100.0,
            max_width: 0.0,
            raster_mode: acacia_text::GlyphRasterMode::Sdf,
        }
    }
}

impl TextRenderer {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_text(&mut self, text: String) {
        self.text = text;
    }

    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    pub fn font(&self) -> AssetRef<Font> {
        AssetRef::new(self.font)
    }

    pub fn set_font(&mut self, font: AssetRef<Font>) {
        self.font = font.id();
    }

    #[must_use]
    pub fn with_font(mut self, font: AssetRef<Font>) -> Self {
        self.font = font.id();
        self
    }

    pub const fn font_size(&self) -> f32 {
        self.font_size
    }

    /// Refuses a size that is not finite and greater than zero.
    pub fn set_font_size(&mut self, font_size: f32) -> Result<(), TextRendererError> {
        self.font_size = check_font_size(font_size)?;
        Ok(())
    }

    pub fn with_font_size(mut self, font_size: f32) -> Result<Self, TextRendererError> {
        self.set_font_size(font_size)?;
        Ok(self)
    }

    pub const fn color(&self) -> Color {
        self.color
    }

    pub fn set_color(&mut self, color: Color) {
        self.color = color;
    }

    #[must_use]
    pub const fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    pub const fn sort_layer(&self) -> SortLayer {
        self.sort_layer
    }

    pub fn set_sort_layer(&mut self, sort_layer: SortLayer) {
        self.sort_layer = sort_layer;
    }

    #[must_use]
    pub const fn with_sort_layer(mut self, sort_layer: SortLayer) -> Self {
        self.sort_layer = sort_layer;
        self
    }

    pub const fn sort_order(&self) -> SortOrder {
        self.sort_order
    }

    pub fn set_sort_order(&mut self, sort_order: SortOrder) {
        self.sort_order = sort_order;
    }

    #[must_use]
    pub const fn with_sort_order(mut self, sort_order: SortOrder) -> Self {
        self.sort_order = sort_order;
        self
    }

    pub const fn visible(&self) -> bool {
        self.visible
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    #[must_use]
    pub const fn with_visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    pub const fn pixels_per_unit(&self) -> f32 {
        self.pixels_per_unit
    }

    /// Refuses a value that is not finite and greater than zero.
    pub fn set_pixels_per_unit(&mut self, pixels_per_unit: f32) -> Result<(), TextRendererError> {
        self.pixels_per_unit = check_pixels_per_unit(pixels_per_unit)?;
        Ok(())
    }

    pub fn with_pixels_per_unit(mut self, pixels_per_unit: f32) -> Result<Self, TextRendererError> {
        self.set_pixels_per_unit(pixels_per_unit)?;
        Ok(self)
    }

    pub const fn max_width(&self) -> f32 {
        self.max_width
    }

    /// Refuses a width that is not finite or below zero.
    pub fn set_max_width(&mut self, max_width: f32) -> Result<(), TextRendererError> {
        self.max_width = check_max_width(max_width)?;
        Ok(())
    }

    pub fn with_max_width(mut self, max_width: f32) -> Result<Self, TextRendererError> {
        self.set_max_width(max_width)?;
        Ok(self)
    }

    pub const fn raster_mode(&self) -> acacia_text::GlyphRasterMode {
        self.raster_mode
    }

    pub fn set_raster_mode(&mut self, raster_mode: acacia_text::GlyphRasterMode) {
        self.raster_mode = raster_mode;
    }

    #[must_use]
    pub const fn with_raster_mode(mut self, raster_mode: acacia_text::GlyphRasterMode) -> Self {
        self.raster_mode = raster_mode;
        self
    }

    pub(crate) fn validate_internal(&self) -> Result<(), TextRendererError> {
        check_font_size(self.font_size)?;
        check_pixels_per_unit(self.pixels_per_unit)?;
        check_max_width(self.max_width)?;
        if [self.color.r(), self.color.g(), self.color.b(), self.color.a()]
            .into_iter()
            .any(|value| !(0.0..=1.0).contains(&value))
        {
            return Err(TextRendererError::InvalidColor);
        }
        Ok(())
    }
}

/// Why a [`TextRenderer`] field was refused. The variants cross the C ABI by
/// their position, in the order of C# `TextRendererError`.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum TextRendererError {
    #[error("FontSize must be finite and greater than zero, found {font_size}")]
    InvalidFontSize { font_size: f32 },
    #[error("PixelsPerUnit must be finite and greater than zero, found {pixels_per_unit}")]
    InvalidPixelsPerUnit { pixels_per_unit: f32 },
    #[error("MaxWidth must be finite and non-negative, found {max_width}")]
    InvalidMaxWidth { max_width: f32 },
    #[error("Color must contain finite RGBA values between zero and one")]
    InvalidColor,
}

fn check_font_size(font_size: f32) -> Result<f32, TextRendererError> {
    if font_size.is_finite() && font_size > 0.0 {
        Ok(font_size)
    } else {
        Err(TextRendererError::InvalidFontSize { font_size })
    }
}

fn check_pixels_per_unit(pixels_per_unit: f32) -> Result<f32, TextRendererError> {
    if pixels_per_unit.is_finite() && pixels_per_unit > 0.0 {
        Ok(pixels_per_unit)
    } else {
        Err(TextRendererError::InvalidPixelsPerUnit { pixels_per_unit })
    }
}

fn check_max_width(max_width: f32) -> Result<f32, TextRendererError> {
    if max_width.is_finite() && max_width >= 0.0 {
        Ok(max_width)
    } else {
        Err(TextRendererError::InvalidMaxWidth { max_width })
    }
}

#[cfg(test)]
#[path = "../tests/world_text/component.rs"]
mod tests;
