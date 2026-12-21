//! Engine-facing viewport math, authoring conversions, GPU sampler descriptors,
//! and validated writes for [`TextRenderer`].

use core::fmt;

use acacia_core::{AssetId, Color};

use crate::camera::{CameraViewport, CameraViewportPixels};
use crate::feature::RenderingPath;
use crate::material::TextureSampler;
use crate::world_text::TextRenderer;

/// The `.acaciadata` `type` name for [`crate::SortLayerSettings`].
pub const SORT_LAYER_SETTINGS_ASSET_TYPE: &str = "SortLayerSettingsAsset";

/// Convert an engine [`crate::RenderGraphError`] into a script-facing [`crate::ScriptPassError`].
pub fn script_pass_error_from_render_graph(error: crate::RenderGraphError) -> crate::ScriptPassError {
    crate::ScriptPassError::RenderGraph {
        detail: error.to_string(),
    }
}

/// Compute the pixel rectangle for `viewport` within a target of `(target_width, target_height)`.
pub fn viewport_pixel_rect(viewport: CameraViewport, target_width: u32, target_height: u32) -> CameraViewportPixels {
    let target_width = target_width.max(1);
    let target_height = target_height.max(1);
    let sanitized = viewport.sanitized();

    let left = (sanitized.x * target_width as f32)
        .floor()
        .clamp(0.0, target_width.saturating_sub(1) as f32) as u32;
    let top = (sanitized.y * target_height as f32)
        .floor()
        .clamp(0.0, target_height.saturating_sub(1) as f32) as u32;
    let right = ((sanitized.x + sanitized.width) * target_width as f32)
        .ceil()
        .clamp((left + 1) as f32, target_width as f32) as u32;
    let bottom = ((sanitized.y + sanitized.height) * target_height as f32)
        .ceil()
        .clamp((top + 1) as f32, target_height as f32) as u32;

    CameraViewportPixels {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

/// Compute the pixel aspect ratio of `viewport` within a target of `(target_width, target_height)`.
pub fn viewport_aspect(viewport: CameraViewport, target_width: u32, target_height: u32) -> f32 {
    let rect = viewport_pixel_rect(viewport, target_width, target_height);
    rect.width as f32 / rect.height.max(1) as f32
}

/// Convert an authored `rendering_path` integer into a [`RenderingPath`].
pub const fn rendering_path_from_authored(value: i64) -> Option<RenderingPath> {
    match value {
        0 => Some(RenderingPath::Forward),
        1 => Some(RenderingPath::ForwardPlus),
        2 => Some(RenderingPath::Deferred),
        _ => None,
    }
}

/// Convert a [`RenderingPath`] into its authored integer value.
pub const fn rendering_path_authored(path: RenderingPath) -> i64 {
    path as i64
}

/// Build the GPU sampler descriptor matching `sampler`.
pub fn texture_sampler_descriptor(sampler: &TextureSampler) -> acacia_rhi::SamplerDescriptor {
    sampler.descriptor_internal()
}

/// Validate all fields of a [`TextRenderer`].
pub fn validate_text_renderer(renderer: &TextRenderer) -> Result<(), &'static str> {
    renderer.validate_internal()
}

/// Validation failure for a [`TextRenderer`] property write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRendererWriteError {
    Invalid(&'static str),
}

impl fmt::Display for TextRendererWriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for TextRendererWriteError {}

/// Validated non-text fields of a [`TextRenderer`], ready to apply.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ValidatedTextRendererFields {
    pub font: AssetId,
    pub font_size: f32,
    pub color: Color,
    pub sort_layer: u8,
    pub sort_order: i16,
    pub visible: bool,
    pub pixels_per_unit: f32,
    pub max_width: f32,
}

/// Validate [`TextRenderer`] fields before mutating or constructing a component.
#[allow(clippy::too_many_arguments)]
pub fn check_text_renderer_fields(
    font: AssetId,
    font_size: f32,
    color: Color,
    sort_layer: u8,
    sort_order: i16,
    visible: bool,
    pixels_per_unit: f32,
    max_width: f32,
) -> Result<ValidatedTextRendererFields, TextRendererWriteError> {
    let candidate = TextRenderer {
        text: String::new(),
        font,
        font_size,
        color,
        sort_layer,
        sort_order,
        visible,
        pixels_per_unit,
        max_width,
    };
    candidate.validate_internal().map_err(TextRendererWriteError::Invalid)?;
    Ok(ValidatedTextRendererFields {
        font,
        font_size,
        color,
        sort_layer,
        sort_order,
        visible,
        pixels_per_unit,
        max_width,
    })
}

/// Apply validated non-text fields to an existing [`TextRenderer`], preserving its text.
pub fn apply_text_renderer_fields(renderer: &mut TextRenderer, fields: ValidatedTextRendererFields) {
    renderer.font = fields.font;
    renderer.font_size = fields.font_size;
    renderer.color = fields.color;
    renderer.sort_layer = fields.sort_layer;
    renderer.sort_order = fields.sort_order;
    renderer.visible = fields.visible;
    renderer.pixels_per_unit = fields.pixels_per_unit;
    renderer.max_width = fields.max_width;
}

/// Construct a validated [`TextRenderer`] from validated fields and text.
pub fn build_text_renderer(fields: ValidatedTextRendererFields, text: String) -> TextRenderer {
    TextRenderer {
        text,
        font: fields.font,
        font_size: fields.font_size,
        color: fields.color,
        sort_layer: fields.sort_layer,
        sort_order: fields.sort_order,
        visible: fields.visible,
        pixels_per_unit: fields.pixels_per_unit,
        max_width: fields.max_width,
    }
}
