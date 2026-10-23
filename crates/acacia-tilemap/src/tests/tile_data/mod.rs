use super::*;
use acacia_core::AssetId;

fn load(bytes: &[u8]) -> Result<TileData, AssetError> {
    TileDataLoader.load(bytes, &mut LoadContext::new(AssetId::new()))
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RectInt {
    RectInt::new(IVec2::new(x, y), IVec2::new(w, h))
}

#[test]
fn empty_tile_data_round_trips() {
    let original = TileData::default();
    let mut context = LoadContext::new(AssetId::new());
    context.extension = Some("acaciadata".to_string());
    assert_eq!(
        TileDataLoader
            .load(&original.to_bytes(), &mut context)
            .unwrap(),
        original
    );
}

#[test]
fn all_cell_state_and_bounds_round_trip() {
    let original = TileData::new(
        rect(-3, 7, 3, 2),
        vec![
            TileCell::EMPTY,
            TileCell::new(0),
            TileCell::new(u32::MAX),
            TileCell::transformed(42, true, false, true),
            TileCell::transformed(7, true, true, true),
            TileCell::EMPTY,
        ],
    )
    .unwrap();
    let mut context = LoadContext::new(AssetId::new());
    context.extension = Some("acaciadata".to_string());
    assert_eq!(
        TileDataLoader
            .load(&original.to_bytes(), &mut context)
            .unwrap(),
        original
    );
}

#[test]
fn new_rejects_cells_that_do_not_fill_the_bounds() {
    let err = TileData::new(rect(0, 0, 2, 2), vec![TileCell::EMPTY; 3])
        .expect_err("three cells for four");
    assert_eq!(
        err,
        TileDataLenMismatch {
            expected: 4,
            actual: 3
        }
    );
    assert_eq!(
        err.to_string(),
        "3 tile cells do not fill bounds of 4 cells"
    );
}

#[test]
fn payload_cells_must_fill_the_stored_bounds() {
    let bytes = typed_payload::encode(
        TileData::TYPE_NAME,
        &RawTileData {
            bounds_min: [0, 0],
            bounds_size: [2, 2],
            tiles: vec![None; 3],
        },
    );
    let error = load(&bytes).expect_err("short payload must fail");
    assert!(
        error
            .to_string()
            .contains("TileData holds 3 cells but its bounds RectInt(0, 0, 2, 2) hold 4"),
        "{error}"
    );
}

#[test]
fn payload_bounds_must_be_representable() {
    for (bounds_min, bounds_size) in [([0, 0], [-1, 1]), ([i32::MAX, 0], [1, 1])] {
        let bytes = typed_payload::encode(
            TileData::TYPE_NAME,
            &RawTileData {
                bounds_min,
                bounds_size,
                tiles: Vec::new(),
            },
        );
        let error = load(&bytes).expect_err("unrepresentable bounds must fail");
        assert!(
            error.to_string().contains("are not representable"),
            "{error}"
        );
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
            flags: (OCCUPIED_BIT >> 32) as u8,
        })
    };
    for tiles in [
        vec![occupied(1), None, occupied(2), None],
        vec![occupied(0); 6],
        vec![None, occupied(300)],
    ] {
        let bytes = typed_payload::encode(TileData::TYPE_NAME, &UnboundedTileData { tiles });
        assert!(load(&bytes).is_err(), "a payload without bounds must fail");
    }
}

#[test]
fn the_unversioned_legacy_formats_are_refused() {
    let mut actldata = b"ACTLDATA".to_vec();
    actldata.extend_from_slice(&(u64::from(42_u32) | OCCUPIED_BIT).to_le_bytes());
    for bytes in [vec![0xff, 0xff, 0x00, 0x00], actldata] {
        assert!(load(&bytes).is_err());
    }
}
fn encoded_payload_cell(tile_id: u32, flags: u8) -> Vec<u8> {
    typed_payload::encode(
        TileData::TYPE_NAME,
        &RawTileData {
            bounds_min: [0, 0],
            bounds_size: [1, 1],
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
    ctx.extension = Some("acaciadata".to_string());
    let _ = TileDataLoader
        .load(&TileData::default().to_bytes(), &mut ctx)
        .expect("load");
    assert!(ctx.dependencies.is_empty());
}

#[test]
fn set_tile_grows_the_bounds_and_reports_whether_the_cell_changed() {
    let mut data = TileData::default();
    assert_eq!(data.set_tile(IVec2::new(4, -2), TileCell::EMPTY), Ok(false));
    assert_eq!(data.cell_bounds(), RectInt::default());

    assert_eq!(data.set_tile(IVec2::new(4, -2), TileCell::new(3)), Ok(true));
    assert_eq!(data.cell_bounds(), rect(4, -2, 1, 1));
    assert_eq!(
        data.set_tile(IVec2::new(4, -2), TileCell::new(3)),
        Ok(false)
    );

    assert_eq!(data.set_tile(IVec2::new(1, 0), TileCell::new(5)), Ok(true));
    assert_eq!(data.cell_bounds(), rect(1, -2, 4, 3));
    assert_eq!(data.get_tile(IVec2::new(4, -2)), TileCell::new(3));
    assert_eq!(data.get_tile(IVec2::new(1, 0)), TileCell::new(5));
    assert_eq!(data.get_tile(IVec2::new(2, -1)), TileCell::EMPTY);
    assert_eq!(data.get_tile(IVec2::new(9, 9)), TileCell::EMPTY);
}

#[test]
fn set_tile_refuses_growth_past_i32_and_keeps_the_data() {
    let mut data = TileData::default();
    data.set_tile(IVec2::ZERO, TileCell::new(1)).unwrap();
    let before = data.clone();
    assert_eq!(
        data.set_tile(IVec2::new(i32::MAX, 0), TileCell::new(2)),
        Err(TilemapBoundsError::Overflow {
            bounds: rect(0, 0, 1, 1),
            cell: IVec2::new(i32::MAX, 0),
        })
    );
    assert_eq!(data, before);
}

#[test]
fn resize_bounds_keeps_the_shared_cells_and_compress_shrinks_to_the_tiles() {
    let mut data = TileData::new(
        rect(0, 0, 3, 2),
        vec![
            TileCell::new(1),
            TileCell::EMPTY,
            TileCell::transformed(2, true, false, false),
            TileCell::EMPTY,
            TileCell::EMPTY,
            TileCell::EMPTY,
        ],
    )
    .unwrap();
    assert_eq!(data.resize_bounds(rect(0, 0, 3, 2)), Ok(false));
    assert_eq!(data.resize_bounds(rect(1, -1, 3, 2)), Ok(true));
    assert_eq!(data.get_tile(IVec2::ZERO), TileCell::EMPTY);
    assert_eq!(
        data.get_tile(IVec2::new(2, 0)),
        TileCell::transformed(2, true, false, false)
    );

    assert_eq!(data.compress_bounds(), Ok(true));
    assert_eq!(data.cell_bounds(), rect(2, 0, 1, 1));
    assert_eq!(data.compress_bounds(), Ok(false));

    data.set_tile(IVec2::new(2, 0), TileCell::EMPTY).unwrap();
    assert_eq!(data.compress_bounds(), Ok(true));
    assert_eq!(data, TileData::default());
}
