use acacia_editor_protocol::EditorHostRequest;
use acacia_tilemap_core::engine::{GridKind, GridLayout, Stagger};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use glam::{IVec2, Vec2};
use serde_json::{Value, json};

use super::answer;

fn call(payload: Value) -> Value {
    let request = EditorHostRequest::new("Acacia.Editor.Session.TileData.Query")
        .with_argument("dimension", "2d".into())
        .with_argument("request", payload.to_string().into());
    let response = answer(&request);
    assert!(response.is_success(), "expected success, got {response:?}");
    serde_json::from_str(response.value.unwrap().as_str().unwrap()).unwrap()
}

fn call_err(payload: Value) -> acacia_editor_protocol::EditorHostResponse {
    let request = EditorHostRequest::new("Acacia.Editor.Session.TileData.Query")
        .with_argument("dimension", "2d".into())
        .with_argument("request", payload.to_string().into());
    let response = answer(&request);
    assert!(!response.is_success(), "expected failure, got {response:?}");
    response
}

#[test]
fn tile_data_2d_codec_sets_fills_resizes_and_compresses_cells_with_flips_and_tint() {
    let bytes = call(json!({"bytes": null, "operation": {"kind": "new"}}))
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        call(json!({"bytes": bytes, "operation": {"kind": "bounds"}})),
        json!({"position": [0, 0], "size": [0, 0]})
    );

    let bytes = call(json!({
        "bytes": bytes,
        "operation": {"kind": "set", "cell": [-2, 3], "tile": 5, "flips": 5, "tint": 19}
    }))
    .as_str()
    .unwrap()
    .to_string();
    assert_eq!(
        call(json!({"bytes": bytes, "operation": {"kind": "get", "cell": [-2, 3]}})),
        json!({"tile": 5, "flips": 5, "tint": 19})
    );
    assert_eq!(
        call(json!({"bytes": bytes, "operation": {"kind": "get", "cell": [0, 0]}})),
        json!({"tile": -1, "flips": 0, "tint": 0})
    );

    let bytes = call(json!({
        "bytes": bytes,
        "operation": {"kind": "fill", "position": [0, 0], "size": [2, 2], "tile": 3, "flips": 2, "tint": 7}
    }))
    .as_str()
    .unwrap()
    .to_string();
    assert_eq!(
        call(json!({"bytes": bytes, "operation": {"kind": "get", "cell": [1, 1]}})),
        json!({"tile": 3, "flips": 2, "tint": 7})
    );

    let bytes = call(json!({
        "bytes": bytes,
        "operation": {
            "kind": "fill",
            "position": [-5000, -5000],
            "size": [10000, 10000],
            "tile": -1,
            "flips": 0,
            "tint": 0
        }
    }))
    .as_str()
    .unwrap()
    .to_string();
    let bytes = call(json!({"bytes": bytes, "operation": {"kind": "compress"}}))
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        call(json!({"bytes": bytes, "operation": {"kind": "bounds"}})),
        json!({"position": [0, 0], "size": [0, 0]})
    );

    call_err(json!({
        "bytes": bytes,
        "operation": {"kind": "set", "cell": [0, 0], "tile": -1, "flips": 1, "tint": 0}
    }));
    call_err(json!({
        "bytes": bytes,
        "operation": {"kind": "set", "cell": [0, 0], "tile": 0, "flips": 8, "tint": 0}
    }));
    call_err(json!({"bytes": "YWJj", "operation": {"kind": "decode"}}));
}

#[test]
fn grid_queries_match_engine_grid_layout_for_all_four_projections_and_bound_large_box_previews() {
    let cases = [
        ("Orthogonal", "Y", "Odd", 0_u32, GridKind::Square, 4_usize),
        ("Isometric", "Y", "Odd", 0_u32, GridKind::Isometric, 4_usize),
        (
            "Staggered",
            "Y",
            "Odd",
            0_u32,
            GridKind::Staggered(Stagger {
                axis: TilemapStaggerAxis::Y,
                index: TilemapStaggerIndex::Odd,
            }),
            4_usize,
        ),
        (
            "Hexagonal",
            "Y",
            "Odd",
            16_u32,
            GridKind::Hexagonal(Stagger {
                axis: TilemapStaggerAxis::Y,
                index: TilemapStaggerIndex::Odd,
            }),
            6_usize,
        ),
        (
            "Hexagonal",
            "X",
            "Even",
            16_u32,
            GridKind::Hexagonal(Stagger {
                axis: TilemapStaggerAxis::X,
                index: TilemapStaggerIndex::Even,
            }),
            6_usize,
        ),
    ];

    for (projection, stagger_axis, stagger_index, hex_side_length, kind, corner_count) in cases {
        let layout = GridLayout::new(kind, Vec2::new(0.32, 0.32), hex_side_length as f32 / 100.0);
        let cell = IVec2::new(2, -3);
        let center = layout.center(cell);
        let got = call(json!({
            "bytes": null,
            "operation": {
                "kind": "cellAt",
                "local": [center.x, center.y],
                "tileSize": [32, 32],
                "pixelsPerUnit": 100.0,
                "projection": projection,
                "staggerAxis": stagger_axis,
                "staggerIndex": stagger_index,
                "hexSideLength": hex_side_length,
            }
        }));
        assert_eq!(
            got,
            json!([2, -3]),
            "projection {projection} ({stagger_axis}/{stagger_index})"
        );

        let outline = call(json!({
            "bytes": null,
            "operation": {
                "kind": "cellOutline",
                "cell": [2, -3],
                "tileSize": [32, 32],
                "pixelsPerUnit": 100.0,
                "projection": projection,
                "staggerAxis": stagger_axis,
                "staggerIndex": stagger_index,
                "hexSideLength": hex_side_length,
            }
        }));
        assert_eq!(outline.as_array().unwrap().len(), corner_count);
    }

    let small = call(json!({
        "bytes": null,
        "operation": {
            "kind": "boxPreview",
            "position": [0, 0],
            "size": [8, 8],
            "tileSize": [32, 32],
            "pixelsPerUnit": 100.0,
            "projection": "Hexagonal",
            "staggerAxis": "Y",
            "staggerIndex": "Odd",
            "hexSideLength": 16,
        }
    }));
    assert_eq!(small["polygons"].as_array().unwrap().len(), 64);
    assert_eq!(small["polygons"][0].as_array().unwrap().len(), 6);

    let large = call(json!({
        "bytes": null,
        "operation": {
            "kind": "boxPreview",
            "position": [0, 0],
            "size": [100001, 100001],
            "tileSize": [32, 32],
            "pixelsPerUnit": 100.0,
            "projection": "Orthogonal",
            "staggerAxis": "Y",
            "staggerIndex": "Odd",
            "hexSideLength": 0,
        }
    }));
    assert_eq!(large["polygons"].as_array().unwrap().len(), 1);
    assert_eq!(large["polygons"][0].as_array().unwrap().len(), 4);
}
