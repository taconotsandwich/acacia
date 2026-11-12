use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::IVec3;

use crate::bounds_int::BoundsInt;
use crate::tilemap3d::tile_data::{RawChunkCells3D, encode_raw};
use crate::tilemap3d::{CellOrientation, TileCell3D, TileData3D, TileData3DLoader};

fn painted() -> TileData3D {
    let mut data = TileData3D::new();
    let turned = CellOrientation::new(17).unwrap();
    for (cell, tile) in [
        (IVec3::new(-17, 0, 3), TileCell3D::new(4, turned)),
        (
            IVec3::new(0, 0, 0),
            TileCell3D::new(0, CellOrientation::IDENTITY),
        ),
        (IVec3::new(15, 31, -1), TileCell3D::new(u32::MAX, turned)),
    ] {
        data.set_tile(cell, tile).unwrap();
    }
    data
}

#[test]
fn tile_data3d_round_trips_and_rejects_unsorted_cells() {
    let data = painted();
    let bytes = data.to_bytes().unwrap();
    let decoded = TileData3D::from_bytes(&bytes).unwrap();
    assert_eq!(decoded, data);
    assert_eq!(decoded.cell_bounds(), data.cell_bounds());
    assert_eq!(decoded.used_cell_count(), 3);
    assert_eq!(
        decoded.to_bytes().unwrap(),
        bytes,
        "equal cells encode to equal bytes"
    );

    let bounds = ([0, 0, 0], [16, 1, 1]);
    let unsorted = encode_raw(
        bounds.0,
        bounds.1,
        vec![([0, 0, 0], vec![(2, 1, 0), (1, 1, 0)])],
    );
    let error = TileData3D::from_bytes(&unsorted).unwrap_err();
    assert!(
        error.to_string().contains("out of order or repeated"),
        "{error}"
    );
}

#[test]
fn tile_data3d_keeps_an_emptied_chunk_out_of_the_payload() {
    let mut data = painted();
    data.set_tile(IVec3::ZERO, TileCell3D::EMPTY).unwrap();
    let decoded = TileData3D::from_bytes(&data.to_bytes().unwrap()).unwrap();
    assert_eq!(decoded, data);
    assert!(decoded.chunk(IVec3::ZERO).is_none());
}

#[test]
fn tile_data3d_decode_rejects_every_non_canonical_payload() {
    let size = [32, 32, 32];
    let min = [-16, -16, -16];
    let cases: [(&str, Vec<RawChunkCells3D>); 6] = [
        ("repeated", vec![([0, 0, 0], vec![(1, 1, 0), (1, 2, 0)])]),
        (
            "out of order",
            vec![([0, 0, 0], vec![(1, 1, 0)]), ([-1, 0, 0], vec![(1, 1, 0)])],
        ),
        (
            "out of order or repeated",
            vec![([0, 0, 0], vec![(1, 1, 0)]), ([0, 0, 0], vec![(2, 1, 0)])],
        ),
        ("holds no cell", vec![([0, 0, 0], vec![])]),
        ("is above 4095", vec![([0, 0, 0], vec![(4096, 1, 0)])]),
        ("is above 23", vec![([0, 0, 0], vec![(0, 1, 24)])]),
    ];
    for (expected, chunks) in cases {
        let error = TileData3D::from_bytes(&encode_raw(min, size, chunks)).unwrap_err();
        assert!(error.to_string().contains(expected), "{expected}: {error}");
    }

    let outside = encode_raw([0, 0, 0], [1, 1, 1], vec![([0, 0, 0], vec![(1, 1, 0)])]);
    let error = TileData3D::from_bytes(&outside).unwrap_err();
    assert!(
        error.to_string().contains("outside the cell bounds"),
        "{error}"
    );

    let overflow = encode_raw([i32::MAX, 0, 0], [2, 1, 1], Vec::new());
    let error = TileData3D::from_bytes(&overflow).unwrap_err();
    assert!(error.to_string().contains("not representable"), "{error}");

    let far = encode_raw(min, size, vec![([i32::MAX, 0, 0], vec![(0, 1, 0)])]);
    let error = TileData3D::from_bytes(&far).unwrap_err();
    assert!(
        error.to_string().contains("outside the cell bounds"),
        "{error}"
    );

    let error = TileData3D::from_bytes(b"not a payload").unwrap_err();
    assert!(!error.to_string().is_empty());
}

#[test]
fn tile_data3d_loader_decodes_the_payload() {
    let data = painted();
    let mut ctx = LoadContext::new(acacia_core::AssetId::new());
    let loaded = TileData3DLoader
        .load(&data.to_bytes().unwrap(), &mut ctx)
        .unwrap();
    assert_eq!(loaded, data);
    assert!(ctx.dependencies.is_empty());
    assert_eq!(TileData3DLoader.extensions(), &["acaciadata"]);
    assert!(TileData3DLoader.load(b"bad", &mut ctx).is_err());
    assert_eq!(
        TileData3D::from_bytes(&TileData3D::new().to_bytes().unwrap())
            .unwrap()
            .cell_bounds(),
        BoundsInt::default()
    );
}

#[test]
fn tile_data3d_authored_source_and_baked_payload_have_one_cell_contract() {
    for data in [painted(), TileData3D::new()] {
        let source = data.to_source().unwrap();
        let header: toml::Value = toml::from_str(&source).unwrap();
        assert_eq!(header["type"].as_str(), Some("acacia.tilemap.tiledata3d"));
        let decoded = TileData3D::from_source(&source).unwrap();
        assert_eq!(decoded, data);
        assert_eq!(decoded.to_source().unwrap(), source);
        assert_eq!(decoded.to_bytes().unwrap(), data.to_bytes().unwrap());
        assert!(TileData3D::from_bytes(source.as_bytes()).is_err());
        assert!(
            std::str::from_utf8(&data.to_bytes().unwrap())
                .ok()
                .is_none_or(|text| TileData3D::from_source(text).is_err())
        );
        assert!(
            TileData3D::from_source(
                &source.replace("acacia.tilemap.tiledata3d", "acacia.tilemap.tileset3d")
            )
            .is_err()
        );
    }
    let invalid = "type = \"acacia.tilemap.tiledata3d\"\nbounds_min = [0, 0, 0]\nbounds_size = [1, 1, 1]\n[[chunks]]\nkey = [0, 0, 0]\ncells = [[0, 7, 24]]\n";
    assert!(
        TileData3D::from_source(invalid)
            .unwrap_err()
            .to_string()
            .contains("orientation 24")
    );
}
