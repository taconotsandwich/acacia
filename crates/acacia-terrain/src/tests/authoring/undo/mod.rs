use super::*;

#[test]
fn crop_heightmap_extracts_exact_subregion() {
    let resolution = 8u32;
    let mut source = vec![0u8; (resolution * resolution) as usize * 2];
    for (i, b) in source.iter_mut().enumerate() {
        *b = i as u8;
    }
    let region = TexelRect::new(1, 2, 3, 4);
    let crop = crop_heightmap(&source, resolution, region, 2);
    assert_eq!(crop.len(), 3 * 4 * 2);

    for dy in 0..region.height {
        let src_y = region.y + dy;
        let src_start = ((src_y * resolution + region.x) as usize) * 2;
        let dst_start = (dy as usize) * (region.width as usize) * 2;
        let row_len = (region.width as usize) * 2;
        assert_eq!(
            &crop[dst_start..dst_start + row_len],
            &source[src_start..src_start + row_len]
        );
    }
}

#[test]
fn crop_heightmap_clips_empty_for_out_of_bounds_region() {
    let resolution = 4u32;
    let source = vec![0u8; (resolution * resolution) as usize * 2];
    let region = TexelRect::new(100, 100, 5, 5);
    let crop = crop_heightmap(&source, resolution, region, 2);
    assert!(crop.is_empty());
}

#[test]
fn crop_heightmap_zero_fills_short_source_rows() {
    let resolution = 4u32;
    let short_source = vec![0xAAu8; 4];
    let region = TexelRect::new(0, 1, 2, 1);
    let crop = crop_heightmap(&short_source, resolution, region, 2);
    assert_eq!(crop, vec![0u8; 4]);
}
