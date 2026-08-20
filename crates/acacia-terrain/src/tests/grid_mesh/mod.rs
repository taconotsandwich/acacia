use super::*;

// ----- CPU-only tests -------------------------------------------------

#[test]
fn u16_index_count_for_default_resolution() {
    // base_resolution = 64 -> 63 * 63 * 6 = 23_814 indices.
    let indices = build_u16_indices(64);
    assert_eq!(indices.len(), 63 * 63 * 6);
    assert_eq!(indices.len(), 23_814);
}

#[test]
fn u16_index_count_for_minimal_resolution() {
    // base_resolution = 2 -> 1 * 1 * 6 = 6 indices, one quad.
    let indices = build_u16_indices(2);
    assert_eq!(indices.len(), 6);
    // First triangle: 0, 1, 2  (bl, br, tl)
    assert_eq!(indices[0..3], [0, 1, 2]);
    // Second triangle: 1, 3, 2  (br, tr, tl)
    assert_eq!(indices[3..6], [1, 3, 2]);
}

#[test]
fn u32_index_count_for_large_resolution() {
    // base_resolution = 512 -> 511 * 511 * 6 = 1_566_726 indices.
    // Past the u16 cap (65_536 vertices = N=256), must use u32.
    let indices = build_u32_indices(512);
    assert_eq!(indices.len(), 511 * 511 * 6);
    // Sanity: the largest index produced is `512 * 512 - 1 = 262_143`
    // — well past `u16::MAX` (65_535).
    assert!(*indices.iter().max().unwrap() > u16::MAX as u32);
}

#[test]
fn ccw_winding_consistent_per_quad() {
    // For the single-quad case the winding is the literal pattern
    // documented in the file header. For larger resolutions every
    // quad must repeat that pattern.
    let n: u32 = 3;
    let indices = build_u16_indices(n);
    // Two triangles per quad, four quads in a 3x3 grid.
    assert_eq!(indices.len(), 2 * 2 * 6);
    for cell_y in 0..(n - 1) {
        for cell_x in 0..(n - 1) {
            let bl = (cell_y * n + cell_x) as u16;
            let br = (cell_y * n + (cell_x + 1)) as u16;
            let tl = ((cell_y + 1) * n + cell_x) as u16;
            let tr = ((cell_y + 1) * n + (cell_x + 1)) as u16;
            let offset = (cell_y * (n - 1) + cell_x) as usize * 6;
            assert_eq!(indices[offset], bl);
            assert_eq!(indices[offset + 1], br);
            assert_eq!(indices[offset + 2], tl);
            assert_eq!(indices[offset + 3], br);
            assert_eq!(indices[offset + 4], tr);
            assert_eq!(indices[offset + 5], tl);
        }
    }
}
