use crate::viewport_contract::ViewportDebugStats;

/// Read the center pixel's RGBA from a tightly packed RGBA8 buffer.
pub fn center_pixel(bytes: &[u8], width: u32, height: u32) -> [u8; 4] {
    let cx = width / 2;
    let cy = height / 2;
    let idx = ((cy * width + cx) * 4) as usize;
    if idx + 4 <= bytes.len() {
        [bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3]]
    } else {
        [0, 0, 0, 0]
    }
}

pub fn viewport_content_ready(stats: &ViewportDebugStats) -> bool {
    if stats.asset_loading > 0 || stats.asset_failed > 0 || stats.asset_missing > 0 {
        return false;
    }

    let expects_2d_content = stats.asset_preload_sprites > 0 || stats.asset_preload_tilesets > 0;
    !expects_2d_content || stats.prepared_viewable_atlases > 0 || stats.prepared_tile_viewable_atlases > 0
}

/// Encode a tightly packed RGBA8 buffer as PNG bytes in memory.
pub fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let buffer = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| "pixel buffer size does not match the frame dimensions".to_string())?;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(buffer)
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|err| err.to_string())?;
    Ok(png.into_inner())
}

pub fn encode_frame(rgba: &[u8], width: u32, height: u32) -> Result<serde_json::Value, String> {
    use base64::Engine as _;
    let png = encode_png(rgba, width, height)?;
    let (non_blank, mean_luma) = acacia_editor::play::summarize_rgba8(rgba);
    Ok(serde_json::json!({
        "width": width, "height": height,
        "nonBlank": non_blank, "meanLuma": mean_luma,
        "pngBase64": base64::engine::general_purpose::STANDARD.encode(&png),
    }))
}

#[cfg(test)]
#[path = "tests/frame_diagnostics/mod.rs"]
mod tests;
