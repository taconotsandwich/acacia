// -----------------------------------------------------------------
// Property-based tests (verification harness, pre-slice-3)
// -----------------------------------------------------------------

mod properties {
    use super::*;
    use proptest::collection::vec;
    use proptest::prelude::*;

    fn arb_format() -> impl Strategy<Value = HeightmapFormat> {
        prop_oneof![
            Just(HeightmapFormat::R16Unorm),
            Just(HeightmapFormat::R32Float),
        ]
    }

    /// Strategy: any well-sized `TerrainTileData` at small resolutions
    /// (2..=8). Keeps proptest fast while still touching every code
    /// path the production encoder/decoder uses.
    fn arb_tile() -> impl Strategy<Value = (TerrainTileData, HeightmapFormat)> {
        (2u32..=8, arb_format(), 0usize..=4, 0u32..16, 0u32..16)
            .prop_flat_map(|(res, format, splat_count, coord_x, coord_y)| {
                let bpt = format.bytes_per_texel();
                let pixel_count = (res * res) as usize;
                let heightmap_strategy = match format {
                    HeightmapFormat::R16Unorm => vec(any::<u8>(), pixel_count * bpt).boxed(),
                    HeightmapFormat::R32Float => vec(
                        any::<f32>().prop_filter("finite height", |value| value.is_finite()),
                        pixel_count,
                    )
                    .prop_map(|values| {
                        values
                            .into_iter()
                            .flat_map(f32::to_le_bytes)
                            .collect::<Vec<_>>()
                    })
                    .boxed(),
                };
                let splatmap_strategy =
                    vec(vec(any::<u8>(), pixel_count * 4), splat_count..=splat_count);
                let detail_strategy = vec(any::<u8>(), pixel_count);
                let bits_strategy = vec(any::<u32>(), HoleMask::word_count(res));
                (
                    Just(res),
                    Just(format),
                    Just(coord_x),
                    Just(coord_y),
                    heightmap_strategy,
                    splatmap_strategy,
                    detail_strategy,
                    bits_strategy,
                )
            })
            .prop_map(|(res, format, x, y, heightmap, splatmaps, detail, bits)| {
                let pixel_count = (res * res) as usize;
                let mask = HoleMask::from_packed(res, bits).expect("valid by construction");
                let heightmap_mips = (1..=required_heightmap_mip_count(res))
                    .map(|level| downsample_heightmap_mip(&heightmap, res, level as u32, format))
                    .collect();
                (
                    TerrainTileData {
                        coord: UVec2::new(x, y),
                        heightmap,
                        heightmap_mips,
                        splatmaps,
                        hole_mask: mask,
                        detail_density: detail,
                        normal_map: vec![0x80; pixel_count * 4],
                    },
                    format,
                )
            })
    }

    proptest! {
        /// Any well-sized tile round-trips through encode + decode
        /// without loss. Sweeps every resolution 2..=8, both
        /// heightmap formats, 0..=4 splatmaps, arbitrary coords and
        /// arbitrary byte contents. Catches any encoder/decoder
        /// asymmetry the hand-written tests didn't reach.
        #[test]
        fn encode_decode_round_trip(
            (tile, format) in arb_tile(),
        ) {
            let bytes = encode_tile(&tile, format).expect("encode any valid tile");
            let decoded = decode_tile(&bytes).expect("decode the encoder's own output");
            prop_assert_eq!(decoded, tile);
        }

        /// `decode_tile` must NEVER panic, no matter what bytes it
        /// is fed. Random inputs sweep the parser's error paths.
        /// This is the cheap-and-dirty fuzz of the binary parser
        /// without needing libfuzzer.
        #[test]
        fn decode_never_panics_on_random_bytes(
            bytes in vec(any::<u8>(), 0..1024),
        ) {
            // Result either way; we only care that it returns.
            let _ = decode_tile(&bytes);
        }

        /// Appending arbitrary junk to a valid encoded tile must
        /// produce a typed `TrailingBytes` error (not a panic, not
        /// a silent accept). The strict trailing-bytes check guards
        /// against an attacker hiding a second payload inside a
        /// legitimate tile blob.
        #[test]
        fn appending_bytes_to_valid_tile_yields_trailing_bytes_error(
            (tile, format) in arb_tile(),
            junk in vec(any::<u8>(), 1..32),
        ) {
            let mut bytes = encode_tile(&tile, format).expect("encode");
            let extra = junk.len();
            bytes.extend(junk);
            let err = decode_tile(&bytes).expect_err("trailing bytes");
            let is_trailing = matches!(err, TileBlobError::TrailingBytes(n) if n == extra);
            prop_assert!(is_trailing);
        }
    }
}
