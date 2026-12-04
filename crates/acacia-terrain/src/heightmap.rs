use crate::TexelRect;
use acacia_core::HeightmapFormat;

/// Encode a sub-rectangle of world-space heights into a heightmap blob.
pub fn write_heights_region(
    heightmap: &mut [u8],
    format: HeightmapFormat,
    resolution: u32,
    height_range: (f32, f32),
    region: TexelRect,
    heights: &[f32],
) {
    let region_width = region.width as usize;
    for row in 0..region.height {
        for col in 0..region.width {
            let index = row as usize * region_width + col as usize;
            let Some(&height) = heights.get(index) else {
                return;
            };
            write_height(
                heightmap,
                format,
                resolution,
                height_range,
                region.x + col,
                region.y + row,
                height,
            );
        }
    }
}

pub(crate) fn write_height(
    heightmap: &mut [u8],
    format: HeightmapFormat,
    resolution: u32,
    height_range: (f32, f32),
    x: u32,
    y: u32,
    height: f32,
) {
    if resolution == 0 || x >= resolution || y >= resolution {
        return;
    }
    let clamped = height.clamp(height_range.0, height_range.1);
    let index = y as usize * resolution as usize + x as usize;
    match format {
        HeightmapFormat::R16Unorm => {
            let byte_index = index * 2;
            if byte_index + 2 > heightmap.len() {
                return;
            }
            let span = (height_range.1 - height_range.0).max(f32::EPSILON);
            let normalized = ((clamped - height_range.0) / span).clamp(0.0, 1.0);
            let raw = (normalized * u16::MAX as f32).round() as u16;
            heightmap[byte_index..byte_index + 2].copy_from_slice(&raw.to_le_bytes());
        }
        HeightmapFormat::R32Float => {
            let byte_index = index * 4;
            if byte_index + 4 > heightmap.len() {
                return;
            }
            heightmap[byte_index..byte_index + 4].copy_from_slice(&clamped.to_le_bytes());
        }
    }
}

#[cfg(test)]
#[path = "tests/heightmap/mod.rs"]
mod tests;
