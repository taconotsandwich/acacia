use acacia_core::AssetId;
use acacia_ecs::Component;
use serde::{Deserialize, Serialize};

/// Standalone text on a node's world plane, without an HTML document.
/// Sorting is within the world UI layer, not interleaved with sprite batches.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields, default)]
pub struct TextRenderer {
    pub text: String,
    pub font: AssetId,
    pub font_size: f32,
    pub color: [f32; 4],
    pub sorting_order: i32,
    pub visible: bool,
    pub pixels_per_unit: f32,
    /// Wrap width in world units, or zero for unbounded lines.
    pub max_width: f32,
}

impl Default for TextRenderer {
    fn default() -> Self {
        Self {
            text: String::new(),
            font: AssetId::NIL,
            font_size: 24.0,
            color: [1.0; 4],
            sorting_order: 0,
            visible: true,
            pixels_per_unit: 100.0,
            max_width: 0.0,
        }
    }
}

impl TextRenderer {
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
        if self
            .color
            .iter()
            .any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
        {
            return Err("Color must contain finite RGBA values between zero and one");
        }
        Ok(())
    }
}

#[path = "text_renderer/descriptor.rs"]
mod descriptor;
pub use descriptor::register_text_renderer_descriptor;

#[cfg(test)]
#[path = "tests/text_renderer/mod.rs"]
mod tests;

impl acacia_ecs::EnableableComponent for TextRenderer {}
