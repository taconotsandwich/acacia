//! Sprite Asset Preview guide parsing, formatting, and pixel painting.
//!
//! Reads `/asset_kind`, `/sprite/border`, and `/sprite/pivot` from an
//! [`AssetEntry`]'s inspector fields so the Asset Preview paints crisp 1-px
//! 9-slice border lines and a pivot crosshair using `acacia-editor-theme`
//! tokens without mutating the cached decoded source pixels.

use acacia_editor::state::AssetEntry;
use acacia_editor_theme::{
    ACCENT, ACCENT_CYAN,
    viewport::{rgba_u8, with_alpha},
};
use image::RgbaImage;

use crate::thumbnails::project_asset_source_path;

/// Parsed 9-slice border (`[left, bottom, right, top]` in source image pixels)
/// and normalized pivot (`[px, py]` in `[0.0..=1.0]`, bottom-left origin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpritePreviewGuides {
    pub border: [f32; 4],
    pub pivot: [f32; 2],
}

impl SpritePreviewGuides {
    /// Deterministic cache-key suffix for these border and pivot settings.
    pub fn signature(self) -> String {
        let [l, b, r, t] = self.border;
        let [px, py] = self.pivot;
        format!("{l:.4},{b:.4},{r:.4},{t:.4}|{px:.4},{py:.4}")
    }
}

/// Extract Sprite 9-slice border and pivot guides when `asset` is imported
/// with `/asset_kind == "sprite"`.
pub fn parse_sprite_preview_guides(asset: &AssetEntry) -> Option<SpritePreviewGuides> {
    let is_sprite = asset
        .inspector_fields
        .iter()
        .any(|field| field.field_key == "/asset_kind" && field.value.trim() == "sprite");
    if !is_sprite {
        return None;
    }
    let border = asset
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "/sprite/border")
        .and_then(|field| parse_f32_array::<4>(&field.value))
        .map(|values| values.map(|v| if v.is_finite() { v.max(0.0) } else { 0.0 }))
        .unwrap_or([0.0; 4]);
    let pivot = asset
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "/sprite/pivot")
        .and_then(|field| parse_f32_array::<2>(&field.value))
        .map(|values| values.map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 }))
        .unwrap_or([0.5, 0.5]);
    Some(SpritePreviewGuides { border, pivot })
}

/// Format a `[left, bottom, right, top]` 9-slice border as a strict JSON float
/// array accepted by `ImporterSettingType::Float`.
pub fn format_sprite_border(border: [f32; 4]) -> String {
    let [l, b, r, t] = border.map(|v| v.max(0.0).round());
    format!("[{l:.1},{b:.1},{r:.1},{t:.1}]")
}

/// Format a normalized `[px, py]` pivot as a strict JSON float array accepted
/// by `ImporterSettingType::Float`.
pub fn format_sprite_pivot(pivot: [f32; 2]) -> String {
    let [px, py] = pivot.map(|v| v.clamp(0.0, 1.0));
    format!("[{px:.4},{py:.4}]")
}

/// Read the source image's `(width, height)` in pixels without decoding its
/// full pixel buffer.
pub fn image_preview_dimensions(project_path: &str, asset_path: &str) -> Option<(u32, u32)> {
    let full = project_asset_source_path(project_path, asset_path);
    let (width, height) = image::image_dimensions(&full).ok()?;
    (width > 0 && height > 0).then_some((width, height))
}

/// Paint 1-px 9-slice border guide lines and a pivot crosshair onto `canvas`,
/// scaling `guides.border` from `source_dimensions` into `canvas` pixels when
/// a large source image was shrunk to fit the preview edge cap.
pub fn paint_sprite_preview_guides(canvas: &mut RgbaImage, source_dimensions: (u32, u32), guides: SpritePreviewGuides) {
    let (width, height) = canvas.dimensions();
    if width == 0 || height == 0 {
        return;
    }
    let src_w = source_dimensions.0.max(1) as f32;
    let src_h = source_dimensions.1.max(1) as f32;
    let scale_x = width as f32 / src_w;
    let scale_y = height as f32 / src_h;
    let max_x = (width - 1) as f32;
    let max_y = (height - 1) as f32;

    let border_color = rgba_u8(with_alpha(ACCENT_CYAN, 0.9));
    let x_left = (guides.border[0].clamp(0.0, src_w) * scale_x).round().clamp(0.0, max_x) as u32;
    let x_right = (width as f32 - guides.border[2].clamp(0.0, src_w) * scale_x)
        .round()
        .clamp(0.0, max_x) as u32;
    let y_top = (guides.border[3].clamp(0.0, src_h) * scale_y).round().clamp(0.0, max_y) as u32;
    let y_bottom = (height as f32 - guides.border[1].clamp(0.0, src_h) * scale_y)
        .round()
        .clamp(0.0, max_y) as u32;

    for y in 0..height {
        blend_straight_rgba(canvas, x_left, y, border_color);
        if x_right != x_left {
            blend_straight_rgba(canvas, x_right, y, border_color);
        }
    }
    for x in 0..width {
        if x != x_left && x != x_right {
            blend_straight_rgba(canvas, x, y_top, border_color);
            if y_bottom != y_top {
                blend_straight_rgba(canvas, x, y_bottom, border_color);
            }
        }
    }

    let pivot_color = rgba_u8(ACCENT);
    let cx = (guides.pivot[0].clamp(0.0, 1.0) * width as f32)
        .round()
        .clamp(0.0, max_x) as i32;
    let cy = ((1.0 - guides.pivot[1].clamp(0.0, 1.0)) * height as f32)
        .round()
        .clamp(0.0, max_y) as i32;
    let radius = (width.min(height) / 16).clamp(3, 8) as i32;
    for dx in -radius..=radius {
        let px = cx + dx;
        if px >= 0 && (px as u32) < width {
            blend_straight_rgba(canvas, px as u32, cy as u32, pivot_color);
        }
    }
    for dy in -radius..=radius {
        if dy == 0 {
            continue;
        }
        let py = cy + dy;
        if py >= 0 && (py as u32) < height {
            blend_straight_rgba(canvas, cx as u32, py as u32, pivot_color);
        }
    }
}

fn parse_f32_array<const N: usize>(raw: &str) -> Option<[f32; N]> {
    let parsed: Vec<f64> = serde_json::from_str(raw.trim()).ok()?;
    if parsed.len() != N {
        return None;
    }
    let mut out = [0.0_f32; N];
    for (slot, value) in out.iter_mut().zip(parsed) {
        *slot = value as f32;
    }
    Some(out)
}

fn blend_straight_rgba(canvas: &mut RgbaImage, x: u32, y: u32, src: [u8; 4]) {
    let sa = f32::from(src[3]) / 255.0;
    if sa <= 0.0 {
        return;
    }
    let dst = canvas.get_pixel_mut(x, y);
    if src[3] == 255 {
        *dst = image::Rgba(src);
        return;
    }
    let da = f32::from(dst[3]) / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        *dst = image::Rgba([0; 4]);
        return;
    }
    let blend = |s: u8, d: u8| -> u8 {
        let value = (f32::from(s) * sa + f32::from(d) * da * (1.0 - sa)) / out_a;
        value.round().clamp(0.0, 255.0) as u8
    };
    *dst = image::Rgba([
        blend(src[0], dst[0]),
        blend(src[1], dst[1]),
        blend(src[2], dst[2]),
        (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]);
}
