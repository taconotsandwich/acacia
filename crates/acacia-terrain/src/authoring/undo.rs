//! Heightmap region cropping helper used by [`crate::authoring::SmoothTool`]
//! to snapshot a brush footprint and its 1-texel neighbour skirt before
//! filtering.

use crate::components::TexelRect;

/// Crop the rectangle `region` out of a tile's heightmap into a
/// freshly-allocated `Vec<u8>`. Row-major, packed contiguously.
/// `bytes_per_texel` is `2` for R16Unorm and `4` for R32Float.
///
/// Texels outside the source bounds are zero-filled.
pub fn crop_heightmap(heightmap: &[u8], resolution: u32, region: TexelRect, bytes_per_texel: usize) -> Vec<u8> {
    let region = region.clip_to(resolution);
    if region.is_empty() {
        return Vec::new();
    }
    let row_stride = resolution as usize * bytes_per_texel;
    let row_bytes = region.width as usize * bytes_per_texel;
    let mut out = Vec::with_capacity(region.height as usize * row_bytes);
    for y in region.y..region.y_end() {
        let row_start = (y as usize) * row_stride + (region.x as usize) * bytes_per_texel;
        let row_end = row_start + row_bytes;
        if row_end <= heightmap.len() {
            out.extend_from_slice(&heightmap[row_start..row_end]);
        } else {
            out.resize(out.len() + row_bytes, 0);
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/authoring/undo/mod.rs"]
mod tests;
