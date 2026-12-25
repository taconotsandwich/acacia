use acacia_binary::{Table, Value};
use acacia_node::node_component::field_error;
use acacia_node::{DescriptorFieldGroup, NodeError};
use acacia_text::GlyphRasterMode;
use glam::Mat4;

use crate::CameraViewportPixels;

pub(crate) const fn default_raster_mode() -> GlyphRasterMode {
    GlyphRasterMode::Sdf
}

pub(crate) const fn raster_mode_from_raw(raw: u8) -> Option<GlyphRasterMode> {
    match raw {
        0 => Some(GlyphRasterMode::Smooth),
        1 => Some(GlyphRasterMode::Sdf),
        2 => Some(GlyphRasterMode::Pixel),
        _ => None,
    }
}

/// Authored node-component field adapter storing [`GlyphRasterMode`] by variant
/// name (`"Smooth"`, `"Sdf"`, `"Pixel"`) with `"Sdf"` as the omitted-field default.
pub(crate) struct RasterModeKey;

impl DescriptorFieldGroup for RasterModeKey {
    type Value = GlyphRasterMode;

    fn group_fields(field: &str, _display: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        vec![acacia_api_desc::field_descriptor!(
            field,
            _display,
            acacia_api_desc::enum_field_type!(vec!["Smooth".to_string(), "Sdf".to_string(), "Pixel".to_string(),]),
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let name = match value {
            GlyphRasterMode::Smooth => "Smooth",
            GlyphRasterMode::Sdf => "Sdf",
            GlyphRasterMode::Pixel => "Pixel",
        };
        table.insert(field.to_string(), Value::String(name.to_string()));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        match table.get(field) {
            None => Ok(GlyphRasterMode::Sdf),
            Some(Value::String(name)) => match name.as_str() {
                "Smooth" => Ok(GlyphRasterMode::Smooth),
                "Sdf" => Ok(GlyphRasterMode::Sdf),
                "Pixel" => Ok(GlyphRasterMode::Pixel),
                _ => Err(field_error(component, field, "expected Smooth, Sdf, or Pixel")),
            },
            Some(_) => Err(field_error(component, field, "expected Smooth, Sdf, or Pixel")),
        }
    }
}

/// Snaps an orthographic, axis-aligned world-text view-projection `matrix` so
/// local layout-pixel `(0, 0)` lands on an exact integer pixel of `viewport`.
///
/// Tilted 3D perspective projections and rotated or skewed 2D transforms keep
/// their original `matrix` so continuous motion never stair-steps.
pub(crate) fn snap_world_text_matrix(mut matrix: Mat4, viewport: CameraViewportPixels) -> Mat4 {
    if viewport.width == 0 || viewport.height == 0 {
        return matrix;
    }
    let w = matrix.w_axis.w;
    if !w.is_finite() || w.abs() <= 1.0e-6 || matrix.x_axis.w.abs() > 1.0e-6 || matrix.y_axis.w.abs() > 1.0e-6 {
        return matrix;
    }
    let half_w = viewport.width as f32 * 0.5;
    let half_h = viewport.height as f32 * 0.5;
    let a = (matrix.x_axis.x / w) * half_w;
    let b = -(matrix.x_axis.y / w) * half_h;
    let c = (matrix.y_axis.x / w) * half_w;
    let d = -(matrix.y_axis.y / w) * half_h;
    let tx = viewport.x as f32 + half_w + (matrix.w_axis.x / w) * half_w;
    let ty = viewport.y as f32 + half_h - (matrix.w_axis.y / w) * half_h;
    let aligned = [a, b, c, d, tx, ty].into_iter().all(f32::is_finite)
        && a.abs() > 1.0e-5
        && d.abs() > 1.0e-5
        && b.abs() <= a.abs() * 1.0e-5
        && c.abs() <= d.abs() * 1.0e-5;
    if !aligned {
        return matrix;
    }
    let bias = 0.5 + (1.0 / 4096.0);
    let snapped_tx = (tx + bias).floor();
    let snapped_ty = (ty + bias).floor();
    matrix.w_axis.x += ((snapped_tx - tx) / half_w) * w;
    matrix.w_axis.y -= ((snapped_ty - ty) / half_h) * w;
    matrix
}

#[cfg(test)]
#[path = "../tests/world_text/pixel_grid.rs"]
mod tests;
