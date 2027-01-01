use super::*;
use acacia_core::AssetId;

fn load(bytes: &[u8]) -> Result<TileData2D, AssetError> {
    TileData2DLoader.load(bytes, &mut LoadContext::new(AssetId::new()))
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RectInt {
    RectInt::new(Vector2Int::new(x, y), Vector2Int::new(w, h))
}

#[test]
fn empty_tile_data_round_trips() {
    let original = TileData2D::default();
    let mut context = LoadContext::new(AssetId::new());
    context.extension = Some("acaciadata".to_string());
    assert_eq!(
        TileData2DLoader
            .load(&original.encode_bytes().unwrap(), &mut context)
            .unwrap(),
        original
    );
}

#[test]
fn all_cell_state_and_bounds_round_trip() {
    let original = TileData2D::new(
        rect(-3, 7, 3, 2),
        vec![
            TileCell2D::EMPTY,
            TileCell2D::new(0),
            TileCell2D::new(u32::MAX),
            TileCell2D::transformed(42, true, false, true),
            TileCell2D::transformed(7, true, true, true).with_tint(255),
            TileCell2D::new(5).with_tint(1),
        ],
    )
    .unwrap();
    let mut context = LoadContext::new(AssetId::new());
    context.extension = Some("acaciadata".to_string());
    assert_eq!(
        TileData2DLoader
            .load(&original.encode_bytes().unwrap(), &mut context)
            .unwrap(),
        original
    );
}

#[test]
fn new_rejects_cells_that_do_not_fill_the_bounds() {
    let err = TileData2D::new(rect(0, 0, 2, 2), vec![TileCell2D::EMPTY; 3]).expect_err("three cells for four");
    assert_eq!(err, TileDataLenMismatch { expected: 4, actual: 3 });
    assert_eq!(err.to_string(), "3 tile cells do not fill bounds of 4 cells");
}

#[test]
fn payload_cells_must_fill_the_stored_bounds() {
    let bytes = typed_payload::encode(
        TileData2D::TYPE_NAME,
        &RawTileData {
            bounds_min: [0, 0],
            bounds_size: [2, 2],
            tiles: vec![None; 3],
        },
    )
    .unwrap();
    let error = load(&bytes).expect_err("short payload must fail");
    assert!(
        error
            .to_string()
            .contains("TileData2D holds 3 cells but its bounds RectInt(0, 0, 2, 2) hold 4"),
        "{error}"
    );
}

#[test]
fn payload_bounds_must_be_representable() {
    for (bounds_min, bounds_size) in [([0, 0], [-1, 1]), ([i32::MAX, 0], [1, 1])] {
        let bytes = typed_payload::encode(
            TileData2D::TYPE_NAME,
            &RawTileData {
                bounds_min,
                bounds_size,
                tiles: Vec::new(),
            },
        )
        .unwrap();
        let error = load(&bytes).expect_err("unrepresentable bounds must fail");
        assert!(error.to_string().contains("are not representable"), "{error}");
    }
}

/// The payload before cell bounds: the cells alone, sized by the node.
#[derive(Serialize)]
struct UnboundedTileData {
    tiles: Vec<Option<TileCellPayload>>,
}

#[test]
fn payloads_without_bounds_are_refused() {
    let occupied = |tile_id| {
        Some(TileCellPayload {
            tile_id,
            flags: (OCCUPIED_BIT >> 32) as u16,
        })
    };
    for tiles in [
        vec![occupied(1), None, occupied(2), None],
        vec![occupied(0); 6],
        vec![None, occupied(300)],
    ] {
        let bytes = typed_payload::encode(TileData2D::TYPE_NAME, &UnboundedTileData { tiles }).unwrap();
        assert!(load(&bytes).is_err(), "a payload without bounds must fail");
    }
}

fn encoded_payload_cell(tile_id: u32, flags: u16) -> Vec<u8> {
    typed_payload::encode(
        TileData2D::TYPE_NAME,
        &RawTileData {
            bounds_min: [0, 0],
            bounds_size: [1, 1],
            tiles: vec![Some(TileCellPayload { tile_id, flags })],
        },
    )
    .unwrap()
}

#[test]
fn reserved_bits_are_rejected() {
    let occupied = (OCCUPIED_BIT >> 32) as u16;
    for reserved in [1 << 12, 1 << 15] {
        let bytes = encoded_payload_cell(0, occupied | reserved);
        let error = load(&bytes).expect_err("reserved bit must fail");
        assert!(error.to_string().contains("reserved bits"), "{reserved:#x}: {error}");
    }
}

#[test]
fn data_on_an_empty_cell_is_rejected() {
    for (tile_id, flags) in [(1, 0), (0, 1 << 1), (0, 1 << 4)] {
        let bytes = encoded_payload_cell(tile_id, flags);
        let error = load(&bytes).expect_err("unoccupied data must fail");
        assert!(error.to_string().contains("without the occupied bit"), "{error}");
    }
}

#[test]
fn every_tint_index_round_trips_on_every_transform() {
    let tiles: Vec<TileCell2D> = (0..=u8::MAX)
        .map(|tint| {
            let bits = tint % 8;
            TileCell2D::transformed(u32::from(tint) * 7, bits & 1 != 0, bits & 2 != 0, bits & 4 != 0).with_tint(tint)
        })
        .collect();
    let original = TileData2D::new(rect(0, 0, 16, 16), tiles).unwrap();
    let decoded = load(&original.encode_bytes().unwrap()).unwrap();
    assert_eq!(decoded, original);
    for (tint, cell) in (0..=u8::MAX).zip(decoded.tiles()) {
        assert_eq!(cell.tint(), tint);
        assert_eq!(cell.tile_id(), Some(u32::from(tint) * 7));
    }
}

/// A cell whose flags are a single byte: room for the occupied bit, the
/// flips and tint indices up to 7.
#[derive(Serialize)]
struct ByteFlagsCell {
    tile_id: u32,
    flags: u8,
}

#[derive(Serialize)]
struct ByteFlagsTileData {
    bounds_min: [i32; 2],
    bounds_size: [i32; 2],
    tiles: Vec<Option<ByteFlagsCell>>,
}

#[test]
fn cells_whose_flags_fit_a_byte_encode_as_one_flag_byte() {
    let cells: Vec<TileCell2D> = (0..16u8)
        .map(|i| TileCell2D::transformed(u32::from(i), i & 1 != 0, i & 2 != 0, i & 4 != 0).with_tint(i / 2))
        .collect();
    let byte_flags = ByteFlagsTileData {
        bounds_min: [0, 0],
        bounds_size: [16, 1],
        tiles: cells
            .iter()
            .map(|cell| {
                Some(ByteFlagsCell {
                    tile_id: cell.tile_id().unwrap(),
                    flags: (cell.0 >> 32) as u8,
                })
            })
            .collect(),
    };
    let byte_bytes = typed_payload::encode(TileData2D::TYPE_NAME, &byte_flags).unwrap();
    let data = TileData2D::new(rect(0, 0, 16, 1), cells).unwrap();

    assert_eq!(data.encode_bytes().unwrap(), byte_bytes);
    assert_eq!(load(&byte_bytes).unwrap(), data);
}

#[test]
fn tint_lives_beside_the_tile_and_its_flips() {
    let cell = TileCell2D::transformed(u32::MAX, true, false, true);
    assert_eq!(cell.tint(), 0);
    let tinted = cell.with_tint(171);
    assert_eq!(tinted.tint(), 171);
    assert_eq!(tinted.tile_id(), Some(u32::MAX));
    assert!(tinted.flip_horizontal() && !tinted.flip_vertical() && tinted.flip_diagonal());
    assert_eq!(tinted.with_tint(0), cell);
    assert_eq!(tinted.with_tint(85).tint(), 85);
    assert_eq!(TileCell2D::EMPTY.with_tint(9), TileCell2D::EMPTY);
    assert_eq!(TileCell2D::EMPTY.tint(), 0);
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
        let cell = TileCell2D::transformed(9, horizontal, vertical, diagonal);
        let actual = cell.transform_point(Vector2::from_array(source)).to_array();
        assert!((actual[0] - expected[0]).abs() < f32::EPSILON);
        assert!((actual[1] - expected[1]).abs() < f32::EPSILON);
    }
}

#[test]
fn loader_records_no_dependencies() {
    let mut ctx = LoadContext::new(AssetId::new());
    ctx.extension = Some("acaciadata".to_string());
    let _ = TileData2DLoader
        .load(&TileData2D::default().encode_bytes().unwrap(), &mut ctx)
        .expect("load");
    assert!(ctx.dependencies.is_empty());
}

#[test]
fn set_tile_grows_the_bounds_and_reports_whether_the_cell_changed() {
    let mut data = TileData2D::default();
    assert_eq!(data.set_tile(Vector2Int::new(4, -2), TileCell2D::EMPTY), Ok(false));
    assert_eq!(data.cell_bounds(), RectInt::default());

    assert_eq!(data.set_tile(Vector2Int::new(4, -2), TileCell2D::new(3)), Ok(true));
    assert_eq!(data.cell_bounds(), rect(4, -2, 1, 1));
    assert_eq!(data.set_tile(Vector2Int::new(4, -2), TileCell2D::new(3)), Ok(false));

    assert_eq!(data.set_tile(Vector2Int::new(1, 0), TileCell2D::new(5)), Ok(true));
    assert_eq!(data.cell_bounds(), rect(1, -2, 4, 3));
    assert_eq!(data.get_tile(Vector2Int::new(4, -2)), TileCell2D::new(3));
    assert_eq!(data.get_tile(Vector2Int::new(1, 0)), TileCell2D::new(5));
    assert_eq!(data.get_tile(Vector2Int::new(2, -1)), TileCell2D::EMPTY);
    assert_eq!(data.get_tile(Vector2Int::new(9, 9)), TileCell2D::EMPTY);
}

#[test]
fn set_tile_refuses_growth_past_i32_and_keeps_the_data() {
    let mut data = TileData2D::default();
    data.set_tile(Vector2Int::ZERO, TileCell2D::new(1)).unwrap();
    let before = data.clone();
    assert_eq!(
        data.set_tile(Vector2Int::new(i32::MAX, 0), TileCell2D::new(2)),
        Err(TilemapBoundsError2D::Overflow {
            bounds: rect(0, 0, 1, 1),
            cell: Vector2Int::new(i32::MAX, 0),
        })
    );
    assert_eq!(data, before);
}

#[test]
fn resize_bounds_keeps_the_shared_cells_and_compress_shrinks_to_the_tiles() {
    let mut data = TileData2D::new(
        rect(0, 0, 3, 2),
        vec![
            TileCell2D::new(1),
            TileCell2D::EMPTY,
            TileCell2D::transformed(2, true, false, false),
            TileCell2D::EMPTY,
            TileCell2D::EMPTY,
            TileCell2D::EMPTY,
        ],
    )
    .unwrap();
    assert_eq!(data.resize_bounds(rect(0, 0, 3, 2)), Ok(false));
    assert_eq!(data.resize_bounds(rect(1, -1, 3, 2)), Ok(true));
    assert_eq!(data.get_tile(Vector2Int::ZERO), TileCell2D::EMPTY);
    assert_eq!(
        data.get_tile(Vector2Int::new(2, 0)),
        TileCell2D::transformed(2, true, false, false)
    );

    assert_eq!(data.compress_bounds(), Ok(true));
    assert_eq!(data.cell_bounds(), rect(2, 0, 1, 1));
    assert_eq!(data.compress_bounds(), Ok(false));

    data.set_tile(Vector2Int::new(2, 0), TileCell2D::EMPTY).unwrap();
    assert_eq!(data.compress_bounds(), Ok(true));
    assert_eq!(data, TileData2D::default());
}

#[test]
fn tile_data_loader_claims_acaciadata_extension() {
    assert_eq!(TileData2DLoader.extensions(), &["acaciadata"]);
}
