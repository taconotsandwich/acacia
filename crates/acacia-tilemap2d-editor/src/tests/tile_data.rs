use acacia_ecs::World;
use acacia_editor::host::NavBakeRequest;
use acacia_editor::host::package_routes::{LiveRouteServices, ManagedToolQueryError};
use acacia_editor::session::EditorJobId;
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_render2d::PixelsPerUnit;
use acacia_tilemap_core::engine::{GridKind, GridLayout, Stagger};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use glam::{IVec2, Vec2};
use serde_json::{Value, json};

use super::answer;

struct WorldServices {
    world: Option<World>,
}

impl LiveRouteServices for WorldServices {
    fn start_nav_mesh_bake(&self, _bake: NavBakeRequest) -> Option<EditorJobId> {
        None
    }

    fn managed_tool_query(
        &self,
        _callback: &str,
        _request: &EditorHostRequest,
    ) -> Result<EditorHostValue, ManagedToolQueryError> {
        Err(ManagedToolQueryError::QueryReplyMessage("unused".into()))
    }

    fn request_viewport_frame(&self) {}

    fn raise_event(&self, _kind: &str) -> bool {
        false
    }

    fn with_viewport_world(&self, visit: &mut dyn FnMut(&World)) -> bool {
        if let Some(world) = &self.world {
            visit(world);
            true
        } else {
            false
        }
    }
}

fn call_with(services: Option<&dyn LiveRouteServices>, payload: Value) -> Value {
    let request = EditorHostRequest::new("Acacia.Editor.Session.TileData.Query")
        .with_argument("dimension", "2d".into())
        .with_argument("request", payload.to_string().into());
    let response = answer(services, &request);
    assert!(response.is_success(), "expected success, got {response:?}");
    serde_json::from_str(response.value.unwrap().as_str().unwrap()).unwrap()
}

fn call(payload: Value) -> Value {
    call_with(None, payload)
}

fn call_err(payload: Value) -> acacia_editor_protocol::EditorHostResponse {
    let request = EditorHostRequest::new("Acacia.Editor.Session.TileData.Query")
        .with_argument("dimension", "2d".into())
        .with_argument("request", payload.to_string().into());
    let response = answer(None, &request);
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
fn set_batch_2d_grows_bounds_once_applies_edits_in_order_and_rejects_invalid_batches() {
    let bytes = call(json!({"bytes": null, "operation": {"kind": "new"}}))
        .as_str()
        .unwrap()
        .to_string();
    let bytes = call(json!({
        "bytes": bytes,
        "operation": {
            "kind": "setBatch",
            "edits": [
                [100, 100, -1, 0, 0],
                [-1, 2, 4, 3, 9],
                [3, 0, 7, 0, 0],
                [-1, 2, -1, 0, 0]
            ]
        }
    }))
    .as_str()
    .unwrap()
    .to_string();
    assert_eq!(
        call(json!({"bytes": bytes, "operation": {"kind": "bounds"}})),
        json!({"position": [-1, 0], "size": [5, 3]})
    );
    assert_eq!(
        call(json!({"bytes": bytes, "operation": {"kind": "get", "cell": [-1, 2]}})),
        json!({"tile": -1, "flips": 0, "tint": 0})
    );
    assert_eq!(
        call(json!({"bytes": bytes, "operation": {"kind": "get", "cell": [3, 0]}})),
        json!({"tile": 7, "flips": 0, "tint": 0})
    );
    call_err(json!({
        "bytes": bytes,
        "operation": {
            "kind": "setBatch",
            "edits": [
                [0, 0, 1, 0, 0],
                [1, 0, -1, 1, 0]
            ]
        }
    }));
}

#[test]
fn huge_fill_and_far_cells_refuse_before_allocating() {
    let empty = call(json!({"bytes": null, "operation": {"kind": "new"}}))
        .as_str()
        .unwrap()
        .to_string();

    for size in [[2049, 2049], [100_000, 100_000]] {
        let fill_err = call_err(json!({
            "bytes": empty,
            "operation": {
                "kind": "fill",
                "position": [0, 0],
                "size": size,
                "tile": 1,
                "flips": 0,
                "tint": 0
            }
        }));
        let fill_msg = fill_err.error.unwrap().message;
        assert!(
            fill_msg.contains("4194304"),
            "expected cell-limit message for fill {size:?}, got: {fill_msg}"
        );
    }

    for far in [[2048, 2048], [100_000, 100_000]] {
        let batch_err = call_err(json!({
            "bytes": empty,
            "operation": {
                "kind": "setBatch",
                "edits": [
                    [0, 0, 1, 0, 0],
                    [far[0], far[1], 1, 0, 0]
                ]
            }
        }));
        let batch_msg = batch_err.error.unwrap().message;
        assert!(
            batch_msg.contains("4194304"),
            "expected cell-limit message for far batch {far:?}, got: {batch_msg}"
        );
    }

    let one_tile = call(json!({
        "bytes": empty,
        "operation": {"kind": "set", "cell": [0, 0], "tile": 1, "flips": 0, "tint": 0}
    }))
    .as_str()
    .unwrap()
    .to_string();
    let set_err = call_err(json!({
        "bytes": one_tile,
        "operation": {"kind": "set", "cell": [3000, 3000], "tile": 1, "flips": 0, "tint": 0}
    }));
    assert!(set_err.error.unwrap().message.contains("4194304"));

    let resize_err = call_err(json!({
        "bytes": empty,
        "operation": {"kind": "resize", "position": [0, 0], "size": [100_000, 100_000]}
    }));
    assert!(resize_err.error.unwrap().message.contains("4194304"));

    // Huge box erase intersects with existing bounds and allocates nothing.
    let erased = call(json!({
        "bytes": one_tile,
        "operation": {
            "kind": "fill",
            "position": [-50_000, -50_000],
            "size": [100_000, 100_000],
            "tile": -1,
            "flips": 0,
            "tint": 0
        }
    }))
    .as_str()
    .unwrap()
    .to_string();
    assert_eq!(
        call(json!({"bytes": erased, "operation": {"kind": "get", "cell": [0, 0]}})),
        json!({"tile": -1, "flips": 0, "tint": 0})
    );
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
            "projection": "Orthogonal",
            "staggerAxis": "Y",
            "staggerIndex": "Odd",
            "hexSideLength": 0,
        }
    }));
    assert_eq!(large["polygons"].as_array().unwrap().len(), 1);
    assert_eq!(large["polygons"][0].as_array().unwrap().len(), 4);
}

#[test]
fn grid_queries_read_world_pixels_per_unit_from_live_viewport() {
    let mut world = World::new();
    world.insert_resource(PixelsPerUnit(16.0));
    let services = WorldServices { world: Some(world) };

    let cell = call_with(
        Some(&services),
        json!({
            "bytes": null,
            "operation": {
                "kind": "cellAt",
                "local": [5.0, 3.0],
                "tileSize": [32, 32],
                "projection": "Orthogonal",
                "staggerAxis": "Y",
                "staggerIndex": "Odd",
                "hexSideLength": 0,
            }
        }),
    );
    assert_eq!(cell, json!([2, 1]));

    let outline = call_with(
        Some(&services),
        json!({
            "bytes": null,
            "operation": {
                "kind": "cellOutline",
                "cell": [2, 1],
                "tileSize": [32, 32],
                "projection": "Orthogonal",
                "staggerAxis": "Y",
                "staggerIndex": "Odd",
                "hexSideLength": 0,
            }
        }),
    );
    assert_eq!(outline, json!([[4.0, 2.0], [6.0, 2.0], [6.0, 4.0], [4.0, 4.0]]));

    let no_world = WorldServices { world: None };
    let default_cell = call_with(
        Some(&no_world),
        json!({
            "bytes": null,
            "operation": {
                "kind": "cellAt",
                "local": [5.0, 3.0],
                "tileSize": [32, 32],
                "projection": "Orthogonal",
                "staggerAxis": "Y",
                "staggerIndex": "Odd",
                "hexSideLength": 0,
            }
        }),
    );
    assert_eq!(default_cell, json!([15, 9]));
}
