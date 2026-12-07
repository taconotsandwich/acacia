use super::*;

fn map(width: u32, height: u32) -> LightmapData {
    LightmapData::new([width, height], vec![0; (width * height * 16) as usize]).unwrap()
}

#[test]
fn placement_preserves_every_map_without_a_fixed_map_count_limit() {
    let maps: Vec<_> = (0..70).map(|_| map(1, 1)).collect();
    let refs: Vec<_> = maps.iter().collect();
    let layout = LightmapAtlasLayout::pack(&refs, 512, 4).unwrap();
    assert_eq!(layout.rows().len(), 70);
    assert_eq!(layout.extent.depth_or_array_layers, 4);
    let positions: std::collections::BTreeSet<_> = layout
        .rows()
        .iter()
        .map(|row| (row.layers[0], row.rect[0], row.rect[1]))
        .collect();
    assert_eq!(positions.len(), 70);
    for row in layout.rows() {
        assert_eq!(&row.rect[2..], &[1, 1]);
        assert_eq!(row.layers, [0, layout.extent.width, layout.extent.height, 4]);
        assert!(row.rect[0] < layout.extent.width);
        assert!(row.rect[1] < layout.extent.height);
    }
}

#[test]
fn page_allocation_checks_actual_dimensions_layers_and_nonfinite_data() {
    let square = map(256, 256);
    assert!(LightmapAtlasLayout::pack(&[&square], 255, 4).is_err());
    assert!(LightmapAtlasLayout::pack(&[&square], 256, 4).is_err());
    let layout = LightmapAtlasLayout::pack(&[&square], 256, 8).unwrap();
    assert_eq!(layout.extent.depth_or_array_layers, 8);
    assert_eq!(layout.rows()[0].layers[0], 4);
    let big = map(2048, 2048);
    let layout = LightmapAtlasLayout::pack(&[&big], 4096, 4).unwrap();
    assert_eq!(
        layout.extent,
        acacia_rhi::Extent3d {
            width: 2048,
            height: 2304,
            depth_or_array_layers: 4,
        }
    );
    assert_eq!(layout.rows()[0].rect, [0, 256, 2048, 2048]);
    let mut invalid = vec![0; 16];
    invalid[7] = 0x7c00;
    let invalid = LightmapData::new([1, 1], invalid).unwrap();
    assert!(LightmapAtlasLayout::pack(&[&invalid], 512, 4).is_err());
}

#[test]
fn a_lookup_row_holds_eight_bytes_per_texel() {
    assert_eq!(lookup_row_bytes(1), 8);
    assert_eq!(lookup_row_bytes(256), 2048);
}
