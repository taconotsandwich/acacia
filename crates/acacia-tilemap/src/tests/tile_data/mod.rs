use super::*;
use acacia_core::AssetId;

fn load(bytes: &[u8]) -> Result<TileData, AssetError> {
    TileDataLoader.load(bytes, &mut LoadContext::new(AssetId::new()))
}

#[test]
fn empty_tile_data_round_trips() {
    let original = TileData::default();
    assert_eq!(load(&original.to_bytes()).unwrap(), original);
}

#[test]
fn all_cell_state_round_trips() {
    let original = TileData::from_tiles(vec![
        TileCell::EMPTY,
        TileCell::new(0),
        TileCell::new(u32::MAX),
        TileCell::transformed(42, true, false, true),
        TileCell::transformed(7, true, true, true),
    ]);
    assert_eq!(load(&original.to_bytes()).unwrap(), original);
}

fn encoded_payload_cell(tile_id: u32, flags: u8) -> Vec<u8> {
    typed_payload::encode(
        TileData::TYPE_NAME,
        &RawTileData {
            tiles: vec![Some(TileCellPayload { tile_id, flags })],
        },
    )
}

#[test]
fn reserved_bits_are_rejected() {
    let bytes = encoded_payload_cell(0, 1 << 7);
    let error = load(&bytes).expect_err("reserved bit must fail");
    assert!(error.to_string().contains("reserved bits"));
}

#[test]
fn data_on_an_empty_cell_is_rejected() {
    let bytes = encoded_payload_cell(1, 0);
    let error = load(&bytes).expect_err("unoccupied data must fail");
    assert!(error.to_string().contains("without the occupied bit"));
}

#[test]
fn transform_order_matches_all_tiled_flag_combinations() {
    let source = [0.2, 0.7];
    let cases = [
        ((false, false, false), [0.2, 0.7]),
        ((true, false, false), [0.8, 0.7]),
        ((false, true, false), [0.2, 0.3]),
        ((true, true, false), [0.8, 0.3]),
        ((false, false, true), [0.7, 0.2]),
        ((true, false, true), [0.3, 0.2]),
        ((false, true, true), [0.7, 0.8]),
        ((true, true, true), [0.3, 0.8]),
    ];
    for ((horizontal, vertical, diagonal), expected) in cases {
        let cell = TileCell::transformed(9, horizontal, vertical, diagonal);
        let actual = cell.transform_point(source);
        assert!((actual[0] - expected[0]).abs() < f32::EPSILON);
        assert!((actual[1] - expected[1]).abs() < f32::EPSILON);
    }
}

#[test]
fn loader_records_no_dependencies() {
    let mut ctx = LoadContext::new(AssetId::new());
    let _ = TileDataLoader
        .load(&TileData::default().to_bytes(), &mut ctx)
        .expect("load");
    assert!(ctx.dependencies.is_empty());
}
