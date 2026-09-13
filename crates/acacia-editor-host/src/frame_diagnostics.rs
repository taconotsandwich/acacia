use crate::viewport_contract::ViewportDebugStats;

/// Non-blank flag + mean luminance (0..=1) of a tightly packed RGBA8 buffer, used
/// by smoke mode to report whether the viewport rendered visible content.
pub fn summarize(pixels: &[u8]) -> (bool, f32) {
    if pixels.len() < 4 {
        return (false, 0.0);
    }
    let first = &pixels[0..3];
    let mut non_blank = false;
    let mut luma_sum = 0.0f64;
    let mut count = 0u64;
    for px in pixels.as_chunks::<4>().0 {
        if &px[0..3] != first {
            non_blank = true;
        }
        luma_sum += 0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64;
        count += 1;
    }
    let mean = if count > 0 {
        (luma_sum / count as f64) / 255.0
    } else {
        0.0
    };
    (non_blank, mean as f32)
}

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
    !expects_2d_content
        || stats.prepared_viewable_atlases > 0
        || stats.prepared_tile_viewable_atlases > 0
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
    let (non_blank, mean_luma) = summarize(rgba);
    Ok(serde_json::json!({
        "width": width, "height": height,
        "nonBlank": non_blank, "meanLuma": mean_luma,
        "pngBase64": base64::engine::general_purpose::STANDARD.encode(&png),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_png_produces_a_valid_png_and_rejects_size_mismatch() {
        // 2x2 opaque red.
        let rgba = [255u8, 0, 0, 255].repeat(4);
        let png = encode_png(&rgba, 2, 2).unwrap();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        // A buffer that does not match the claimed dimensions is rejected, not a panic.
        assert!(encode_png(&rgba, 4, 4).is_err());
    }
}
