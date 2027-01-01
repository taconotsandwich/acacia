use acacia_core::engine::{ToGlam, ToScript, script_slice};
use std::collections::HashMap;

use acacia_core::{AssetId, Color, ShadowCastingMode, Vector3Int};
use acacia_tilemap_core::{AutoTile, AutoTileError, AutoTileMode, AutoTileSet, AutoTileTerrain, AutoTileTransforms};
use glam::IVec3;
use proptest::prelude::*;

use crate::auto_tile::transform_peering_3d;
use crate::engine::new_tileset_3d_with_auto_tiles;
use crate::{
    CellAxis, CellOrientation, TileCell3D, TileCollision3D, TileDef3D, TileNavigationSource3D, Tilemap3D,
    TilemapCellLayout, Tileset3D,
};

fn tile3d(id: u32, auto_tile: Option<AutoTile>) -> TileDef3D {
    TileDef3D {
        id,
        name: format!("tile_{id}"),
        preview: AssetId::NIL,
        parts: Vec::new(),
        collision: TileCollision3D::None,
        navigation: TileNavigationSource3D::None,
        navigation_area: None,
        shadow_casting_mode: ShadowCastingMode::On,
        properties: HashMap::new(),
        auto_tile,
        scene: None,
        draw: true,
    }
}

fn make_set(name: &str, mode: AutoTileMode, terrains: &[&str], rotate: bool, prefer: bool) -> AutoTileSet {
    AutoTileSet {
        name: name.into(),
        mode,
        terrains: terrains
            .iter()
            .map(|t| AutoTileTerrain {
                name: (*t).into(),
                color: Color::WHITE,
            })
            .collect(),
        transforms: AutoTileTransforms {
            flip_horizontal: false,
            flip_vertical: false,
            rotate,
            prefer_untransformed: prefer,
        },
    }
}

#[test]
fn positive_y_peering_rotation_matches_cell_orientation_rotate_offset() {
    let offsets = [
        IVec3::new(1, 0, 0),
        IVec3::new(0, 0, -1),
        IVec3::new(-1, 0, 0),
        IVec3::new(0, 0, 1),
        IVec3::new(1, 0, -1),
        IVec3::new(-1, 0, -1),
        IVec3::new(-1, 0, 1),
        IVec3::new(1, 0, 1),
    ];
    let base = [Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(6), Some(7)];
    for turns in 0_u8..4 {
        let ori = CellOrientation::from_up(CellAxis::PositiveY, turns).unwrap();
        let (rotated, above, below) = transform_peering_3d(base, Some(8), Some(9), TilemapCellLayout::Square, ori);
        assert_eq!(above, Some(8));
        assert_eq!(below, Some(9));
        for (src, &dir) in offsets.iter().enumerate() {
            let dst_dir = ori.rotate(dir.to_script());
            let dst = offsets.iter().position(|&d| d == dst_dir.to_glam()).unwrap();
            assert_eq!(rotated[dst], Some(src as u8), "turns={turns} src={src} dst={dst}");
        }
    }
}

#[test]
fn case6_3d_wall_above_floor_with_above_below_rotation_and_erase() {
    let f = Some(0_u8);
    let w = Some(1_u8);
    let set = make_set("Dungeon", AutoTileMode::Sides, &["Floor", "Wall"], true, true);
    let tiles = vec![
        // 0: floor_open
        tile3d(
            0,
            Some(AutoTile {
                set: 0,
                terrain: f,
                peering: [None; 8],
                above: None,
                below: None,
                weight: 1.0,
            }),
        ),
        // 1: floor_under_wall
        tile3d(
            1,
            Some(AutoTile {
                set: 0,
                terrain: f,
                peering: [None; 8],
                above: w,
                below: None,
                weight: 1.0,
            }),
        ),
        // 2: wall_base
        tile3d(
            2,
            Some(AutoTile {
                set: 0,
                terrain: w,
                peering: [None; 8],
                above: None,
                below: f,
                weight: 1.0,
            }),
        ),
        // 3: wall_base_end (+X side connects to Wall, Floor below)
        tile3d(
            3,
            Some(AutoTile {
                set: 0,
                terrain: w,
                peering: [w, None, None, None, None, None, None, None],
                above: None,
                below: f,
                weight: 1.0,
            }),
        ),
        // 4: wall_floating_end (+X side connects to Wall, empty below)
        tile3d(
            4,
            Some(AutoTile {
                set: 0,
                terrain: w,
                peering: [w, None, None, None, None, None, None, None],
                above: None,
                below: None,
                weight: 1.0,
            }),
        ),
    ];
    let tileset = new_tileset_3d_with_auto_tiles(tiles, vec![set]).unwrap();
    let mut map = Tilemap3D::new();

    // 1. Floor at (0, 0, 0)
    map.set_auto_tile(Vector3Int::new(0, 0, 0), 0, 0, &tileset).unwrap();
    assert_eq!(
        map.get_tile(Vector3Int::new(0, 0, 0)),
        TileCell3D::new(0, CellOrientation::IDENTITY)
    );

    // 2. Wall at (0, 1, 0) directly above floor
    map.set_auto_tile(Vector3Int::new(0, 1, 0), 0, 1, &tileset).unwrap();
    assert_eq!(
        map.get_tile(Vector3Int::new(0, 1, 0)),
        TileCell3D::new(2, CellOrientation::IDENTITY)
    );
    assert_eq!(
        map.get_tile(Vector3Int::new(0, 0, 0)),
        TileCell3D::new(1, CellOrientation::IDENTITY)
    );

    // 3. Wall at (0, 1, -1) (-Z beside (0, 1, 0), empty below) -> rotates wall ends!
    map.set_auto_tile(Vector3Int::new(0, 1, -1), 0, 1, &tileset).unwrap();
    assert_eq!(
        map.get_tile(Vector3Int::new(0, 1, 0)),
        TileCell3D::new(3, CellOrientation::from_up(CellAxis::PositiveY, 1).unwrap())
    );
    assert_eq!(
        map.get_tile(Vector3Int::new(0, 1, -1)),
        TileCell3D::new(4, CellOrientation::from_up(CellAxis::PositiveY, 3).unwrap())
    );

    // 4. Erase (0, 1, 0) -> floor returns to floor_open, (0, 1, -1) stays a wall (never cleared).
    map.erase_auto_tile(Vector3Int::new(0, 1, 0), 0, &tileset).unwrap();
    assert!(map.get_tile(Vector3Int::new(0, 1, 0)).is_empty());
    assert_eq!(
        map.get_tile(Vector3Int::new(0, 0, 0)),
        TileCell3D::new(0, CellOrientation::IDENTITY)
    );
    assert_eq!(map.get_tile(Vector3Int::new(0, 1, -1)).tile_id(), Some(4));
}

#[test]
fn hex_3d_auto_tiling_supports_180_rotation_and_vertical_neighbors() {
    let w = Some(0_u8);
    let set = make_set("Hex3D", AutoTileMode::Sides, &["Wall"], true, true);
    let tiles = vec![
        // 0: isolated
        tile3d(
            0,
            Some(AutoTile {
                set: 0,
                terrain: w,
                peering: [None; 8],
                above: None,
                below: None,
                weight: 1.0,
            }),
        ),
        // 1: side 0 (+X) connected; 180-deg rotation turns it to side 3 (-X)
        tile3d(
            1,
            Some(AutoTile {
                set: 0,
                terrain: w,
                peering: [w, None, None, None, None, None, None, None],
                above: None,
                below: None,
                weight: 1.0,
            }),
        ),
        // 2: isolated with Wall above
        tile3d(
            2,
            Some(AutoTile {
                set: 0,
                terrain: w,
                peering: [None; 8],
                above: w,
                below: None,
                weight: 1.0,
            }),
        ),
    ];
    let ts = new_tileset_3d_with_auto_tiles(tiles, vec![set]).unwrap();
    let mut map = Tilemap3D::new();
    map.set_cell_layout(TilemapCellLayout::Hexagonal);

    map.set_auto_tiles(&[Vector3Int::new(0, 0, 0), Vector3Int::new(1, 0, 0)], 0, 0, &ts)
        .unwrap();
    assert_eq!(
        map.get_tile(Vector3Int::new(0, 0, 0)),
        TileCell3D::new(1, CellOrientation::IDENTITY)
    );
    assert_eq!(
        map.get_tile(Vector3Int::new(1, 0, 0)),
        TileCell3D::new(1, CellOrientation::from_up(CellAxis::PositiveY, 2).unwrap())
    );

    // Paint above (0, 0, 0) on an isolated column at (5, 0, 0).
    map.set_auto_tiles(&[Vector3Int::new(5, 0, 0), Vector3Int::new(5, 1, 0)], 0, 0, &ts)
        .unwrap();
    assert_eq!(map.get_tile(Vector3Int::new(5, 0, 0)).tile_id(), Some(2));
}

#[test]
fn tilemap3d_errors_erase_other_set_atomic_overflow_and_seed_determinism() {
    let set = make_set("Var", AutoTileMode::Sides, &["Stone"], false, false);
    let ts = new_tileset_3d_with_auto_tiles(
        vec![
            tile3d(
                0,
                Some(AutoTile {
                    set: 0,
                    terrain: Some(0),
                    peering: [None; 8],
                    above: None,
                    below: None,
                    weight: 1.0,
                }),
            ),
            tile3d(
                1,
                Some(AutoTile {
                    set: 0,
                    terrain: Some(0),
                    peering: [None; 8],
                    above: None,
                    below: None,
                    weight: 1.0,
                }),
            ),
            tile3d(2, None),
        ],
        vec![set],
    )
    .unwrap();

    let mut m1 = Tilemap3D::new().with_auto_tile_seed(99);
    let mut m2 = Tilemap3D::new().with_auto_tile_seed(99);
    let cells: Vec<IVec3> = (0..16).map(|x| IVec3::new(x, 0, 0)).collect();
    let mut rev = cells.clone();
    rev.reverse();
    m1.set_auto_tiles(script_slice(&cells), 0, 0, &ts).unwrap();
    m2.set_auto_tiles(script_slice(&rev), 0, 0, &ts).unwrap();
    for &c in &cells {
        assert_eq!(m1.get_tile(c.to_script()), m2.get_tile(c.to_script()));
    }

    // Plain tile 2 is untouched by erase_auto_tile on set 0.
    m1.set_tile(Vector3Int::new(0, 5, 0), TileCell3D::new(2, CellOrientation::IDENTITY))
        .unwrap();
    m1.erase_auto_tile(Vector3Int::new(0, 5, 0), 0, &ts).unwrap();
    assert_eq!(m1.get_tile(Vector3Int::new(0, 5, 0)).tile_id(), Some(2));

    // Batch whose last cell overflows i32 bounds fails atomically with zero changes.
    let before_bounds = m1.cell_bounds();
    let before_count = m1.used_cell_count();
    assert_eq!(
        m1.set_auto_tiles(&[Vector3Int::new(0, 2, 0), Vector3Int::new(i32::MAX, 0, 0)], 0, 0, &ts),
        Err(AutoTileError::BoundsOverflow)
    );
    assert_eq!(m1.cell_bounds(), before_bounds);
    assert_eq!(m1.used_cell_count(), before_count);
    assert!(m1.get_tile(Vector3Int::new(0, 2, 0)).is_empty());
}

/// Complete 64-tile 3D Sides tileset (4 horizontal sides + above + below = 6 bits).
fn complete_3d_sides_tileset() -> Tileset3D {
    let set = make_set("Cube", AutoTileMode::Sides, &["Solid"], true, true);
    let tiles = (0_u32..64)
        .map(|mask| {
            let mut a = AutoTile::empty(0);
            a.terrain = Some(0);
            for s in 0..4 {
                a.peering[s] = ((mask >> s) & 1 != 0).then_some(0);
            }
            a.above = ((mask >> 4) & 1 != 0).then_some(0);
            a.below = ((mask >> 5) & 1 != 0).then_some(0);
            tile3d(mask, Some(a))
        })
        .collect();
    new_tileset_3d_with_auto_tiles(tiles, vec![set]).unwrap()
}

proptest! {
    #[test]
    fn proptest_3d_changed_cells_match_horizontal_and_vertical_neighbors(
        ops in prop::collection::vec((prop::bool::ANY, -2_i32..=2, 0_i32..=2, -2_i32..=2), 1..20)
    ) {
        let ts = complete_3d_sides_tileset();
        let mut map = Tilemap3D::new();
        let offsets = [
            IVec3::new(1, 0, 0),
            IVec3::new(0, 0, -1),
            IVec3::new(-1, 0, 0),
            IVec3::new(0, 0, 1),
        ];

        for (is_set, x, y, z) in ops {
            let cell = IVec3::new(x, y, z);
            if is_set {
                map.set_auto_tile(cell.to_script(), 0, 0, &ts).unwrap();
            } else {
                map.erase_auto_tile(cell.to_script(), 0, &ts).unwrap();
            }
            for by in -1..=3 {
                for bz in -3..=3 {
                    for bx in -3..=3 {
                        let c = IVec3::new(bx, by, bz);
                        let tile = map.get_tile(c.to_script());
                        let Some(id) = tile.tile_id() else { continue };
                        let auto = ts.tile_by_id(id).unwrap().auto_tile.unwrap();
                        let (p, above, below) = transform_peering_3d(
                            auto.peering,
                            auto.above,
                            auto.below,
                            TilemapCellLayout::Square,
                            tile.orientation(),
                        );
                        for (s, &off) in offsets.iter().enumerate() {
                            let expected = (!map.get_tile((c + off).to_script()).is_empty()).then_some(0);
                            prop_assert_eq!(p[s], expected, "side {} at {}", s, c);
                        }
                        prop_assert_eq!(above, (!map.get_tile((c + IVec3::Y).to_script()).is_empty()).then_some(0));
                        prop_assert_eq!(below, (!map.get_tile((c - IVec3::Y).to_script()).is_empty()).then_some(0));
                    }
                }
            }
        }
    }
}
