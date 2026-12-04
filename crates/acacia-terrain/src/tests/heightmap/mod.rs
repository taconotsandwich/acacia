use super::*;
use crate::query::sample_height_nearest;

#[test]
fn a_region_covering_the_whole_tile_stores_every_height() {
    let resolution = 3;
    let range = (0.0, 80.0);
    let heights: Vec<f32> = (0..9).map(|index| index as f32 * 10.0).collect();
    for (format, texel_bytes) in [(HeightmapFormat::R16Unorm, 2), (HeightmapFormat::R32Float, 4)] {
        let mut heightmap = vec![0; 9 * texel_bytes];
        let region = TexelRect {
            x: 0,
            y: 0,
            width: 3,
            height: 3,
        };
        write_heights_region(&mut heightmap, format, resolution, range, region, &heights);
        for (index, expected) in heights.iter().enumerate() {
            let (x, y) = (index as u32 % 3, index as u32 / 3);
            let stored = sample_height_nearest(&heightmap, format, resolution, range, x, y);
            assert!((stored - expected).abs() < 0.01, "{format:?} at ({x}, {y}): {stored}");
        }
    }
}
