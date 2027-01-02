use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::engine::script_slice;
use acacia_core::{AssetId, Color, Rect, Vector2, Vector2Int};
use acacia_loader::Handle;
use acacia_render2d::TextureAtlas;
use acacia_tilemap_core::engine::{GridKind, GridLayout, Stagger, enclosing_sides_4, enclosing_sides_hex};
use acacia_tilemap_core::{
    AutoTile, AutoTileError, AutoTileMode, AutoTileSet, AutoTileTerrain, AutoTileTransforms, TilemapStaggerAxis,
    TilemapStaggerIndex,
};
use glam::{IVec2, UVec2, Vec2};
use proptest::prelude::*;

use super::*;
use crate::engine::tilemap2d::new_tileset_2d_with_auto_tiles;
use crate::{TileCell2D, TileData2D, TileDef2D, Tilemap2D, TilemapProjection, Tileset2D};

fn make_map(projection: TilemapProjection) -> Tilemap2D {
    Tilemap2D::default()
        .with_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()))
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
        .with_projection(projection)
}

fn tile_def(auto_tile: Option<AutoTile>) -> TileDef2D {
    let mut def = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)));
    def.auto_tile = auto_tile;
    def
}

fn make_set(name: &str, mode: AutoTileMode, terrains: &[&str], transforms: AutoTileTransforms) -> AutoTileSet {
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
        transforms,
    }
}

fn build_tileset(sets: Vec<AutoTileSet>, defs: Vec<TileDef2D>) -> Tileset2D {
    new_tileset_2d_with_auto_tiles(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::splat(16),
        defs,
        sets,
    )
    .expect("valid test tileset")
}

/// Complete centered 1-terrain square wall tileset for a mode:
/// - Sides: 16 tiles (tile id = 4-bit side mask)
/// - Corners: 16 tiles (tile id = 4-bit corner mask)
/// - CornersAndSides: 256 tiles (tile id = 8-bit peering mask)
fn square_wall_tileset(mode: AutoTileMode) -> Tileset2D {
    let set = make_set("Wall", mode, &["Wall"], AutoTileTransforms::default());
    let defs = match mode {
        AutoTileMode::Sides => (0_u32..16)
            .map(|mask| {
                let mut a = AutoTile::empty(0);
                a.terrain = Some(0);
                for s in 0..4 {
                    a.peering[s] = ((mask >> s) & 1 != 0).then_some(0);
                }
                tile_def(Some(a))
            })
            .collect(),
        AutoTileMode::Corners => (0_u32..16)
            .map(|mask| {
                let mut a = AutoTile::empty(0);
                a.terrain = Some(0);
                for k in 0..4 {
                    a.peering[4 + k] = ((mask >> k) & 1 != 0).then_some(0);
                }
                tile_def(Some(a))
            })
            .collect(),
        AutoTileMode::CornersAndSides => (0_u32..256)
            .map(|mask| {
                let mut a = AutoTile::empty(0);
                a.terrain = Some(0);
                for s in 0..8 {
                    a.peering[s] = ((mask >> s) & 1 != 0).then_some(0);
                }
                tile_def(Some(a))
            })
            .collect(),
        _ => unreachable!(),
    };
    build_tileset(vec![set], defs)
}

/// Complete 64-tile centered 1-terrain hexagonal wall tileset (tile id = 6-bit mask).
fn hex_wall_tileset(mode: AutoTileMode) -> Tileset2D {
    let set = make_set("HexWall", mode, &["Wall"], AutoTileTransforms::default());
    let defs = (0_u32..64)
        .map(|mask| {
            let mut a = AutoTile::empty(0);
            a.terrain = Some(0);
            for s in 0..6 {
                a.peering[s] = ((mask >> s) & 1 != 0).then_some(0);
            }
            tile_def(Some(a))
        })
        .collect();
    build_tileset(vec![set], defs)
}

/// Complete 16-tile Tiled corner Wang set for `{Dirt=0, Grass=1}` (tile id = 4-bit corner mask: bit k = Grass at 4+k).
fn tiled_corner_dirt_grass_tileset() -> Tileset2D {
    let set = make_set(
        "GrassDirt",
        AutoTileMode::Corners,
        &["Dirt", "Grass"],
        AutoTileTransforms::default(),
    );
    let defs = (0_u32..16)
        .map(|mask| {
            let mut a = AutoTile::empty(0);
            for k in 0..4 {
                a.peering[4 + k] = Some(u8::from((mask >> k) & 1 != 0));
            }
            tile_def(Some(a))
        })
        .collect();
    build_tileset(vec![set], defs)
}

/// Complete 64-tile hexagonal boundary Wang set for `{Dirt=0, Grass=1}` in `mode`.
fn hex_boundary_dirt_grass_tileset(mode: AutoTileMode) -> Tileset2D {
    let set = make_set("HexGrassDirt", mode, &["Dirt", "Grass"], AutoTileTransforms::default());
    let defs = (0_u32..64)
        .map(|mask| {
            let mut a = AutoTile::empty(0);
            for s in 0..6 {
                a.peering[s] = Some(u8::from((mask >> s) & 1 != 0));
            }
            tile_def(Some(a))
        })
        .collect();
    build_tileset(vec![set], defs)
}

/// Complete 16-tile Tiled edge Wang set for 1 terrain (`Road=0`, `None`=no road).
fn tiled_road_edge_tileset(include_empty_tile: bool) -> Tileset2D {
    let set = make_set("Roads", AutoTileMode::Sides, &["Road"], AutoTileTransforms::default());
    let start = if include_empty_tile { 0 } else { 1 };
    let defs = (start..16_u32)
        .map(|mask| {
            let mut a = AutoTile::empty(0);
            for s in 0..4 {
                a.peering[s] = ((mask >> s) & 1 != 0).then_some(0);
            }
            tile_def(Some(a))
        })
        .collect();
    build_tileset(vec![set], defs)
}

fn peering_of(map: &Tilemap2D, tileset: &Tileset2D, cell: IVec2, mode: AutoTileMode) -> [Option<u8>; 8] {
    let c = map.get_tile(cell.to_script());
    let id = c.tile_id().expect("occupied cell");
    let auto = tileset.tile_by_id(id).unwrap().auto_tile.unwrap();
    transform_peering_2d(auto.peering, map.grid_kind(), mode, Flips2D::from_cell(c))
}

#[test]
fn flip_permutations_match_grid_layout_directions_on_every_2d_grid() {
    // Verify Square, Isometric, Staggered, and Hexagonal flip permutations
    // directly against transforming the geometric direction vectors of `GridLayout`.
    let kinds = [
        (GridKind::Square, AutoTileMode::CornersAndSides, false),
        (GridKind::Isometric, AutoTileMode::CornersAndSides, false),
        (
            GridKind::Staggered(Stagger {
                axis: TilemapStaggerAxis::Y,
                index: TilemapStaggerIndex::Odd,
            }),
            AutoTileMode::CornersAndSides,
            false,
        ),
        (
            GridKind::Hexagonal(Stagger {
                axis: TilemapStaggerAxis::Y,
                index: TilemapStaggerIndex::Odd,
            }),
            AutoTileMode::Sides,
            true,
        ),
        (
            GridKind::Hexagonal(Stagger {
                axis: TilemapStaggerAxis::Y,
                index: TilemapStaggerIndex::Odd,
            }),
            AutoTileMode::Corners,
            true,
        ),
        (
            GridKind::Hexagonal(Stagger {
                axis: TilemapStaggerAxis::X,
                index: TilemapStaggerIndex::Odd,
            }),
            AutoTileMode::Sides,
            true,
        ),
        (
            GridKind::Hexagonal(Stagger {
                axis: TilemapStaggerAxis::X,
                index: TilemapStaggerIndex::Odd,
            }),
            AutoTileMode::Corners,
            true,
        ),
    ];

    for (kind, mode, is_hex) in kinds {
        let layout = GridLayout::new(kind, Vec2::splat(32.0), if is_hex { 16.0 } else { 0.0 });
        let origin = layout.center(IVec2::ZERO);
        let (neighbors, count) = kind.neighbors(IVec2::ZERO);
        let slot_dirs: Vec<Vec2> = (0..count)
            .map(|slot| {
                if is_hex && mode == AutoTileMode::Corners {
                    let (s1, s2) = enclosing_sides_hex(slot);
                    let d1 = (layout.center(neighbors[s1]) - origin).normalize();
                    let d2 = (layout.center(neighbors[s2]) - origin).normalize();
                    (d1 + d2).normalize()
                } else {
                    (layout.center(neighbors[slot]) - origin).normalize()
                }
            })
            .collect();

        let all = allowed_flips_2d(
            kind,
            AutoTileTransforms {
                flip_horizontal: true,
                flip_vertical: true,
                rotate: true,
                prefer_untransformed: false,
            },
        );
        let mut base = [None; 8];
        for (i, slot) in base.iter_mut().enumerate().take(count) {
            *slot = Some(i as u8);
        }
        for flips in all {
            let permuted = transform_peering_2d(base, kind, mode, flips);
            for (src, &dir) in slot_dirs.iter().enumerate() {
                // Convert world (+Y up) to image (+Y down), apply (D, H, V), convert back.
                let (mut x, mut y_img) = (dir.x, -dir.y);
                if flips.diagonal {
                    std::mem::swap(&mut x, &mut y_img);
                }
                if flips.horizontal {
                    x = -x;
                }
                if flips.vertical {
                    y_img = -y_img;
                }
                let target = Vec2::new(x, -y_img);
                let dst = slot_dirs
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.dot(target).partial_cmp(&b.1.dot(target)).unwrap())
                    .unwrap()
                    .0;
                assert_eq!(
                    permuted[dst],
                    Some(src as u8),
                    "{kind:?} {mode:?} {flips:?}: src {src} should move to dst {dst}"
                );
            }
        }
    }
}

#[test]
fn case1_wall_single_pair_and_2x2_block_per_mode_square_and_hex() {
    // Square: Sides, Corners, CornersAndSides
    for mode in [
        AutoTileMode::Sides,
        AutoTileMode::Corners,
        AutoTileMode::CornersAndSides,
    ] {
        let ts = square_wall_tileset(mode);
        let mut map = make_map(TilemapProjection::Orthogonal);

        // 1a: isolated wall at (0, 0) -> mask 0 in every mode.
        map.set_auto_tile(Vector2Int::new(0, 0), 0, 0, &ts).unwrap();
        assert_eq!(map.get_tile(Vector2Int::new(0, 0)).tile_id(), Some(0));

        // 1b: paint (1, 0) beside it.
        map.set_auto_tile(Vector2Int::new(1, 0), 0, 0, &ts).unwrap();
        match mode {
            AutoTileMode::Sides | AutoTileMode::CornersAndSides => {
                assert_eq!(map.get_tile(Vector2Int::new(0, 0)).tile_id(), Some(1 << 0)); // East
                assert_eq!(map.get_tile(Vector2Int::new(1, 0)).tile_id(), Some(1 << 2)); // West
            }
            AutoTileMode::Corners => {
                assert_eq!(map.get_tile(Vector2Int::new(0, 0)).tile_id(), Some(0));
                assert_eq!(map.get_tile(Vector2Int::new(1, 0)).tile_id(), Some(0));
            }
            _ => unreachable!(),
        }

        // 1c: complete 2x2 block with (0, 1) and (1, 1).
        map.set_auto_tiles(&[Vector2Int::new(0, 1), Vector2Int::new(1, 1)], 0, 0, &ts)
            .unwrap();
        match mode {
            AutoTileMode::Sides => {
                assert_eq!(map.get_tile(Vector2Int::new(0, 0)).tile_id(), Some((1 << 0) | (1 << 1)));
                assert_eq!(map.get_tile(Vector2Int::new(1, 0)).tile_id(), Some((1 << 1) | (1 << 2)));
                assert_eq!(map.get_tile(Vector2Int::new(0, 1)).tile_id(), Some((1 << 0) | (1 << 3)));
                assert_eq!(map.get_tile(Vector2Int::new(1, 1)).tile_id(), Some((1 << 2) | (1 << 3)));
            }
            AutoTileMode::Corners => {
                assert_eq!(map.get_tile(Vector2Int::new(0, 0)).tile_id(), Some(1 << 0)); // NE
                assert_eq!(map.get_tile(Vector2Int::new(1, 0)).tile_id(), Some(1 << 1)); // NW
                assert_eq!(map.get_tile(Vector2Int::new(0, 1)).tile_id(), Some(1 << 3)); // SE
                assert_eq!(map.get_tile(Vector2Int::new(1, 1)).tile_id(), Some(1 << 2)); // SW
            }
            AutoTileMode::CornersAndSides => {
                assert_eq!(
                    map.get_tile(Vector2Int::new(0, 0)).tile_id(),
                    Some((1 << 0) | (1 << 1) | (1 << 4))
                );
                assert_eq!(
                    map.get_tile(Vector2Int::new(1, 0)).tile_id(),
                    Some((1 << 1) | (1 << 2) | (1 << 5))
                );
                assert_eq!(
                    map.get_tile(Vector2Int::new(0, 1)).tile_id(),
                    Some((1 << 0) | (1 << 3) | (1 << 7))
                );
                assert_eq!(
                    map.get_tile(Vector2Int::new(1, 1)).tile_id(),
                    Some((1 << 2) | (1 << 3) | (1 << 6))
                );
            }
            _ => unreachable!(),
        }
    }

    // Hexagonal: 1 cell -> pair -> 3-cell triangle around shared vertex 0 (between sides 0 and 1).
    for mode in [
        AutoTileMode::Sides,
        AutoTileMode::Corners,
        AutoTileMode::CornersAndSides,
    ] {
        let ts = hex_wall_tileset(mode);
        let mut map = make_map(TilemapProjection::Hexagonal);
        let (n0, _) = map.grid_kind().neighbors(IVec2::ZERO);
        let c0 = IVec2::ZERO;
        let c1 = n0[0];
        let c2 = n0[1];

        map.set_auto_tile(c0.to_script(), 0, 0, &ts).unwrap();
        assert_eq!(map.get_tile(c0.to_script()).tile_id(), Some(0));

        map.set_auto_tile(c1.to_script(), 0, 0, &ts).unwrap();
        if mode == AutoTileMode::Corners {
            assert_eq!(map.get_tile(c0.to_script()).tile_id(), Some(0));
            assert_eq!(map.get_tile(c1.to_script()).tile_id(), Some(0));
        } else {
            assert_eq!(map.get_tile(c0.to_script()).tile_id(), Some(1 << 0));
            assert_eq!(map.get_tile(c1.to_script()).tile_id(), Some(1 << 3));
        }

        map.set_auto_tile(c2.to_script(), 0, 0, &ts).unwrap();
        if mode == AutoTileMode::Corners {
            // Exactly vertex 0 (between sides 0 and 1) is filled on c0.
            assert_eq!(map.get_tile(c0.to_script()).tile_id(), Some(1 << 0));
            assert_ne!(map.get_tile(c1.to_script()).tile_id(), Some(0));
            assert_ne!(map.get_tile(c2.to_script()).tile_id(), Some(0));
        } else {
            assert_eq!(map.get_tile(c0.to_script()).tile_id(), Some((1 << 0) | (1 << 1)));
        }
    }
}

#[test]
fn case2_grass_into_dirt_field_finite_and_2x1_strip_square_and_hex() {
    let ts = tiled_corner_dirt_grass_tileset();
    let d = Some(0_u8);
    let g = Some(1_u8);

    // 2a: interior 5x5 Dirt field, paint (0, 0) Grass.
    let mut map = make_map(TilemapProjection::Orthogonal);
    let field: Vec<IVec2> = (-2..=2).flat_map(|y| (-2..=2).map(move |x| IVec2::new(x, y))).collect();
    map.set_auto_tiles(script_slice(&field), 0, 0, &ts).unwrap();
    map.set_auto_tile(Vector2Int::ZERO, 0, 1, &ts).unwrap();
    assert_eq!(
        &peering_of(&map, &ts, IVec2::new(0, 0), AutoTileMode::Corners)[4..8],
        &[g, g, g, g]
    );
    assert_eq!(
        &peering_of(&map, &ts, IVec2::new(1, 0), AutoTileMode::Corners)[4..8],
        &[d, g, g, d]
    );
    assert_eq!(
        &peering_of(&map, &ts, IVec2::new(0, 1), AutoTileMode::Corners)[4..8],
        &[d, d, g, g]
    );
    assert_eq!(
        &peering_of(&map, &ts, IVec2::new(-1, 0), AutoTileMode::Corners)[4..8],
        &[g, d, d, g]
    );
    assert_eq!(
        &peering_of(&map, &ts, IVec2::new(0, -1), AutoTileMode::Corners)[4..8],
        &[g, g, d, d]
    );
    assert_eq!(
        &peering_of(&map, &ts, IVec2::new(1, 1), AutoTileMode::Corners)[4..8],
        &[d, d, g, d]
    );
    assert_eq!(
        &peering_of(&map, &ts, IVec2::new(-1, 1), AutoTileMode::Corners)[4..8],
        &[d, d, d, g]
    );
    assert_eq!(
        &peering_of(&map, &ts, IVec2::new(-1, -1), AutoTileMode::Corners)[4..8],
        &[g, d, d, d]
    );
    assert_eq!(
        &peering_of(&map, &ts, IVec2::new(1, -1), AutoTileMode::Corners)[4..8],
        &[d, g, d, d]
    );

    // 2b: 2x1 Dirt strip on empty map, painting (0, 0) Grass aligns the neighbor's shared corners.
    let mut strip = make_map(TilemapProjection::Orthogonal);
    strip
        .set_auto_tiles(&[Vector2Int::new(0, 0), Vector2Int::new(1, 0)], 0, 0, &ts)
        .unwrap();
    strip.set_auto_tile(Vector2Int::new(0, 0), 0, 1, &ts).unwrap();
    assert_eq!(
        &peering_of(&strip, &ts, IVec2::new(0, 0), AutoTileMode::Corners)[4..8],
        &[g, g, g, g]
    );
    assert_eq!(
        &peering_of(&strip, &ts, IVec2::new(1, 0), AutoTileMode::Corners)[4..8],
        &[d, g, g, d]
    );

    // 2c: Hexagonal Dirt field, paint (0, 0) Grass.
    let hex_ts = hex_boundary_dirt_grass_tileset(AutoTileMode::Corners);
    let mut hex_map = make_map(TilemapProjection::Hexagonal);
    let hex_cells: Vec<IVec2> = (-2..=2).flat_map(|y| (-2..=2).map(move |x| IVec2::new(x, y))).collect();
    hex_map.set_auto_tiles(script_slice(&hex_cells), 0, 0, &hex_ts).unwrap();
    hex_map.set_auto_tile(Vector2Int::ZERO, 0, 1, &hex_ts).unwrap();
    assert_eq!(
        &peering_of(&hex_map, &hex_ts, IVec2::ZERO, AutoTileMode::Corners)[0..6],
        &[g, g, g, g, g, g]
    );
    // Every neighbor in ring updates its two shared vertices with (0,0) to Grass and keeps outer 4 Dirt.
    let (ring, _) = hex_map.grid_kind().neighbors(IVec2::ZERO);
    for n in ring.into_iter().take(6) {
        let p = peering_of(&hex_map, &hex_ts, n, AutoTileMode::Corners);
        let grass_count = p[0..6].iter().filter(|&&v| v == g).count();
        assert_eq!(grass_count, 2, "hex neighbor {n} must have 2 Grass vertices: {p:?}");
    }
}

#[test]
fn case3_road_bend_batch_and_incremental_square_and_hex() {
    let ts = tiled_road_edge_tileset(true);
    let road = [IVec2::new(0, 0), IVec2::new(1, 0), IVec2::new(1, 1)];

    let mut batch_map = make_map(TilemapProjection::Orthogonal);
    batch_map.set_auto_tiles(script_slice(&road), 0, 0, &ts).unwrap();
    assert_eq!(batch_map.get_tile(Vector2Int::new(0, 0)).tile_id(), Some(1 << 0)); // East dead-end
    assert_eq!(
        batch_map.get_tile(Vector2Int::new(1, 0)).tile_id(),
        Some((1 << 1) | (1 << 2))
    ); // NW bend
    assert_eq!(batch_map.get_tile(Vector2Int::new(1, 1)).tile_id(), Some(1 << 3)); // South dead-end

    // Painting one-by-one in any order produces the identical map.
    for perm in [
        [road[0], road[1], road[2]],
        [road[2], road[1], road[0]],
        [road[1], road[0], road[2]],
    ] {
        let mut inc = make_map(TilemapProjection::Orthogonal);
        for c in perm {
            inc.set_auto_tile(c.to_script(), 0, 0, &ts).unwrap();
        }
        for c in road {
            assert_eq!(inc.get_tile(c.to_script()), batch_map.get_tile(c.to_script()));
        }
    }

    // Hexagonal 3-cell road with a bend (c0 -> c1 -> c2 where c1 is neighbor 0 of c0 and c2 is neighbor 1 of c1).
    let hex_ts = hex_boundary_dirt_grass_tileset(AutoTileMode::Sides);
    let mut hex_batch = make_map(TilemapProjection::Hexagonal);
    let c0 = IVec2::ZERO;
    let c1 = hex_batch.grid_kind().neighbors(c0).0[0];
    let c2 = hex_batch.grid_kind().neighbors(c1).0[1];
    hex_batch
        .set_auto_tiles(&[c0.to_script(), c1.to_script(), c2.to_script()], 0, 1, &hex_ts)
        .unwrap();
    let mut hex_rev = make_map(TilemapProjection::Hexagonal);
    hex_rev
        .set_auto_tiles(
            &[c2.to_script(), c1.to_script(), c0.to_script(), c1.to_script()],
            0,
            1,
            &hex_ts,
        )
        .unwrap();
    for c in [c0, c1, c2] {
        assert_eq!(hex_batch.get_tile(c.to_script()), hex_rev.get_tile(c.to_script()));
    }
}

#[test]
fn case4_two_terrains_side_by_side_in_corners_and_sides_square_and_hex() {
    // Centered set with Grass(0) and Dirt(1) transitioning across shared edge/corners.
    let set = make_set(
        "Biomes",
        AutoTileMode::CornersAndSides,
        &["Grass", "Dirt"],
        AutoTileTransforms::default(),
    );
    let g = Some(0_u8);
    let d = Some(1_u8);
    let defs = vec![
        // 0: Grass bottom-edge with Dirt on E and NE: sides=[D,G,G,_], corners=[D,G,_,_]
        tile_def(Some(AutoTile {
            set: 0,
            terrain: g,
            peering: [d, g, g, None, d, g, None, None],
            above: None,
            below: None,
            weight: 1.0,
        })),
        // 1: Dirt bottom-edge with Grass on W and NW: sides=[D,D,G,_], corners=[D,G,_,_]
        tile_def(Some(AutoTile {
            set: 0,
            terrain: d,
            peering: [d, d, g, None, d, g, None, None],
            above: None,
            below: None,
            weight: 1.0,
        })),
        // 2: fallback Grass
        tile_def(Some(AutoTile {
            set: 0,
            terrain: g,
            peering: [None; 8],
            above: None,
            below: None,
            weight: 1.0,
        })),
        // 3: fallback Dirt
        tile_def(Some(AutoTile {
            set: 0,
            terrain: d,
            peering: [None; 8],
            above: None,
            below: None,
            weight: 1.0,
        })),
    ];
    let ts = build_tileset(vec![set], defs);
    let mut map = make_map(TilemapProjection::Orthogonal);
    map.set_auto_tiles(
        &[
            Vector2Int::new(0, 0),
            Vector2Int::new(1, 0),
            Vector2Int::new(0, 1),
            Vector2Int::new(1, 1),
        ],
        0,
        0,
        &ts,
    )
    .unwrap();
    map.set_auto_tiles(
        &[
            Vector2Int::new(2, 0),
            Vector2Int::new(3, 0),
            Vector2Int::new(2, 1),
            Vector2Int::new(3, 1),
        ],
        0,
        1,
        &ts,
    )
    .unwrap();
    assert_eq!(map.get_tile(Vector2Int::new(1, 0)).tile_id(), Some(0));
    assert_eq!(map.get_tile(Vector2Int::new(2, 0)).tile_id(), Some(1));

    // Hexagonal CornersAndSides with two terrains side by side.
    let hex_set = make_set(
        "HexBiomes",
        AutoTileMode::CornersAndSides,
        &["Grass", "Dirt"],
        AutoTileTransforms::default(),
    );
    let hex_ts = build_tileset(
        vec![hex_set],
        vec![
            tile_def(Some(AutoTile {
                set: 0,
                terrain: g,
                peering: [d, None, None, None, None, None, None, None],
                above: None,
                below: None,
                weight: 1.0,
            })),
            tile_def(Some(AutoTile {
                set: 0,
                terrain: d,
                peering: [None, None, None, g, None, None, None, None],
                above: None,
                below: None,
                weight: 1.0,
            })),
            tile_def(Some(AutoTile {
                set: 0,
                terrain: g,
                peering: [None; 8],
                above: None,
                below: None,
                weight: 1.0,
            })),
            tile_def(Some(AutoTile {
                set: 0,
                terrain: d,
                peering: [None; 8],
                above: None,
                below: None,
                weight: 1.0,
            })),
        ],
    );
    let mut hex_map = make_map(TilemapProjection::Hexagonal);
    let east = hex_map.grid_kind().neighbors(IVec2::ZERO).0[0];
    hex_map.set_auto_tile(Vector2Int::ZERO, 0, 0, &hex_ts).unwrap();
    hex_map.set_auto_tile(east.to_script(), 0, 1, &hex_ts).unwrap();
    assert_eq!(hex_map.get_tile(Vector2Int::ZERO).tile_id(), Some(0));
    assert_eq!(hex_map.get_tile(east.to_script()).tile_id(), Some(1));
}

#[test]
fn case5_erase_middle_of_3x3_block_and_ignore_other_sets_square_and_hex() {
    // 5a: Centered wall set per mode.
    let block: Vec<IVec2> = (-1..=1).flat_map(|y| (-1..=1).map(move |x| IVec2::new(x, y))).collect();
    for mode in [
        AutoTileMode::Sides,
        AutoTileMode::Corners,
        AutoTileMode::CornersAndSides,
    ] {
        let ts = square_wall_tileset(mode);
        let mut map = make_map(TilemapProjection::Orthogonal);
        map.set_auto_tiles(script_slice(&block), 0, 0, &ts).unwrap();
        map.erase_auto_tile(Vector2Int::ZERO, 0, &ts).unwrap();
        assert!(map.get_tile(Vector2Int::ZERO).is_empty());
        match mode {
            AutoTileMode::Sides | AutoTileMode::CornersAndSides => {
                // East cell (1,0) connects only N (bit 1) and S (bit 3).
                assert_eq!(map.get_tile(Vector2Int::new(1, 0)).tile_id(), Some((1 << 1) | (1 << 3)));
                // NE cell (1,1) connects W (bit 2) and S (bit 3), no corners filled.
                assert_eq!(map.get_tile(Vector2Int::new(1, 1)).tile_id(), Some((1 << 2) | (1 << 3)));
            }
            AutoTileMode::Corners => {
                for &c in &block {
                    if c != IVec2::ZERO {
                        assert_eq!(map.get_tile(c.to_script()).tile_id(), Some(0));
                    }
                }
            }
            _ => unreachable!(),
        }
    }

    // 5b: Tiled corner set with {None, Grass} tiles: erasing center clears facing corners.
    let none_grass_ts = {
        let set = make_set(
            "GrassCutout",
            AutoTileMode::Corners,
            &["Grass"],
            AutoTileTransforms::default(),
        );
        let defs = (0_u32..16)
            .map(|mask| {
                let mut a = AutoTile::empty(0);
                for k in 0..4 {
                    a.peering[4 + k] = ((mask >> k) & 1 != 0).then_some(0);
                }
                tile_def(Some(a))
            })
            .collect();
        build_tileset(vec![set], defs)
    };
    let mut gmap = make_map(TilemapProjection::Orthogonal);
    let field: Vec<IVec2> = (-2..=2).flat_map(|y| (-2..=2).map(move |x| IVec2::new(x, y))).collect();
    gmap.set_auto_tiles(script_slice(&field), 0, 0, &none_grass_ts).unwrap();
    gmap.erase_auto_tile(Vector2Int::ZERO, 0, &none_grass_ts).unwrap();
    assert!(gmap.get_tile(Vector2Int::ZERO).is_empty());
    // (1,0): NE=G, NW=None, SW=None, SE=G -> mask (1<<0)|(1<<3) = 9
    assert_eq!(
        gmap.get_tile(Vector2Int::new(1, 0)).tile_id(),
        Some((1 << 0) | (1 << 3))
    );
    // (1,1): SW=None, others G -> mask (1<<0)|(1<<1)|(1<<3) = 11
    assert_eq!(
        gmap.get_tile(Vector2Int::new(1, 1)).tile_id(),
        Some((1 << 0) | (1 << 1) | (1 << 3))
    );

    // 5c: erase_auto_tiles leaves cells of another set or plain tiles untouched without error.
    let multi_ts = build_tileset(
        vec![
            make_set("SetA", AutoTileMode::Sides, &["A"], AutoTileTransforms::default()),
            make_set("SetB", AutoTileMode::Sides, &["B"], AutoTileTransforms::default()),
        ],
        vec![
            tile_def(Some(AutoTile {
                set: 0,
                terrain: Some(0),
                peering: [None; 8],
                above: None,
                below: None,
                weight: 1.0,
            })),
            tile_def(Some(AutoTile {
                set: 1,
                terrain: Some(0),
                peering: [None; 8],
                above: None,
                below: None,
                weight: 1.0,
            })),
            tile_def(None),
        ],
    );
    let mut mmap = make_map(TilemapProjection::Orthogonal);
    mmap.set_auto_tile(Vector2Int::new(0, 0), 0, 0, &multi_ts).unwrap();
    mmap.set_auto_tile(Vector2Int::new(1, 0), 1, 0, &multi_ts).unwrap();
    mmap.set_tile(Vector2Int::new(2, 0), TileCell2D::new(2)).unwrap();
    mmap.erase_auto_tiles(
        &[
            Vector2Int::new(0, 0),
            Vector2Int::new(1, 0),
            Vector2Int::new(2, 0),
            Vector2Int::new(3, 0),
        ],
        0,
        &multi_ts,
    )
    .unwrap();
    assert!(mmap.get_tile(Vector2Int::new(0, 0)).is_empty());
    assert_eq!(mmap.get_tile(Vector2Int::new(1, 0)).tile_id(), Some(1));
    assert_eq!(mmap.get_tile(Vector2Int::new(2, 0)).tile_id(), Some(2));
    assert!(mmap.get_tile(Vector2Int::new(3, 0)).is_empty());

    // 5d: Hexagonal 7-cell flower (center + 6 neighbors), erase center -> each neighbor drops its facing side.
    let hex_ts = hex_wall_tileset(AutoTileMode::Sides);
    let mut hex_map = make_map(TilemapProjection::Hexagonal);
    let (ring, _) = hex_map.grid_kind().neighbors(IVec2::ZERO);
    let mut flower = vec![IVec2::ZERO];
    flower.extend(ring.into_iter().take(6));
    hex_map.set_auto_tiles(script_slice(&flower), 0, 0, &hex_ts).unwrap();
    hex_map.erase_auto_tile(Vector2Int::ZERO, 0, &hex_ts).unwrap();
    assert!(hex_map.get_tile(Vector2Int::ZERO).is_empty());
    for (dir, &n) in ring.iter().take(6).enumerate() {
        let mask = hex_map.get_tile(n.to_script()).tile_id().unwrap();
        let opp = (dir + 3) % 6;
        assert_eq!(
            mask & (1 << opp),
            0,
            "hex neighbor {n} must close side facing erased center"
        );
    }
}

#[test]
fn boundary_corner_isolated_cell_vs_side_road_and_flips_and_seed_and_tint() {
    // Corner set with None tiles (no all-None tile) picks full grass on an isolated cell.
    let corner_ts = build_tileset(
        vec![make_set(
            "C",
            AutoTileMode::Corners,
            &["Grass"],
            AutoTileTransforms::default(),
        )],
        vec![
            tile_def(Some(AutoTile {
                set: 0,
                terrain: None,
                peering: [None, None, None, None, Some(0), None, None, None],
                above: None,
                below: None,
                weight: 1.0,
            })),
            tile_def(Some(AutoTile {
                set: 0,
                terrain: None,
                peering: [None, None, None, None, Some(0), Some(0), Some(0), Some(0)],
                above: None,
                below: None,
                weight: 1.0,
            })),
        ],
    );
    let mut cmap = make_map(TilemapProjection::Orthogonal);
    cmap.set_auto_tile(Vector2Int::ZERO, 0, 0, &corner_ts).unwrap();
    assert_eq!(cmap.get_tile(Vector2Int::ZERO).tile_id(), Some(1));

    // Side road set with no all-None tile picks a dead end (1 side) over a 4-way cross.
    let road_ts = tiled_road_edge_tileset(false);
    let mut rmap = make_map(TilemapProjection::Orthogonal);
    rmap.set_auto_tile(Vector2Int::ZERO, 0, 0, &road_ts).unwrap();
    let picked = rmap.get_tile(Vector2Int::ZERO).tile_id().unwrap();
    let p = road_ts.tile_by_id(picked).unwrap().auto_tile.unwrap().peering;
    assert_eq!(p[0..4].iter().filter(|v| v.is_some()).count(), 1);

    // Rotation + prefer_untransformed: 1 dead-end tile (open East) covers all 4 directions.
    let rot_ts = build_tileset(
        vec![make_set(
            "RotWall",
            AutoTileMode::Sides,
            &["Wall"],
            AutoTileTransforms {
                flip_horizontal: false,
                flip_vertical: false,
                rotate: true,
                prefer_untransformed: true,
            },
        )],
        vec![tile_def(Some(AutoTile {
            set: 0,
            terrain: Some(0),
            peering: [Some(0), None, None, None, None, None, None, None],
            above: None,
            below: None,
            weight: 1.0,
        }))],
    );
    let mut rot_map = make_map(TilemapProjection::Orthogonal);
    rot_map
        .set_auto_tiles(&[Vector2Int::new(0, 0), Vector2Int::new(1, 0)], 0, 0, &rot_ts)
        .unwrap();
    let left = rot_map.get_tile(Vector2Int::new(0, 0));
    let right = rot_map.get_tile(Vector2Int::new(1, 0));
    assert_eq!(Flips2D::from_cell(left), Flips2D::IDENTITY);
    assert_eq!(
        peering_of(&rot_map, &rot_ts, IVec2::new(1, 0), AutoTileMode::Sides)[0..4],
        [None, None, Some(0), None]
    );
    assert!(!Flips2D::from_cell(right).is_identity());

    // Seed determinism + weighted variants + tint preservation.
    let weighted_ts = build_tileset(
        vec![make_set(
            "Var",
            AutoTileMode::Sides,
            &["Floor"],
            AutoTileTransforms::default(),
        )],
        vec![
            tile_def(Some(AutoTile {
                set: 0,
                terrain: Some(0),
                peering: [None; 8],
                above: None,
                below: None,
                weight: 1.0,
            })),
            tile_def(Some(AutoTile {
                set: 0,
                terrain: Some(0),
                peering: [None; 8],
                above: None,
                below: None,
                weight: 1.0,
            })),
        ],
    );
    let cells: Vec<IVec2> = (0..32).map(|x| IVec2::new(x, 0)).collect();
    let mut m1 = make_map(TilemapProjection::Orthogonal).with_auto_tile_seed(42);
    let mut m2 = make_map(TilemapProjection::Orthogonal).with_auto_tile_seed(42);
    m1.set_auto_tiles(script_slice(&cells), 0, 0, &weighted_ts).unwrap();
    let mut rev_cells = cells.clone();
    rev_cells.reverse();
    m2.set_auto_tiles(script_slice(&rev_cells), 0, 0, &weighted_ts).unwrap();
    for &c in &cells {
        assert_eq!(m1.get_tile(c.to_script()), m2.get_tile(c.to_script()));
    }
    // Tint on an already-occupied cell is preserved on re-solve.
    m1.set_tile(Vector2Int::ZERO, TileCell2D::new(0).with_tint(7)).unwrap();
    m1.set_auto_tile(Vector2Int::ZERO, 0, 0, &weighted_ts).unwrap();
    assert_eq!(m1.get_tile(Vector2Int::ZERO).tint(), 7);
}

#[test]
fn errors_and_atomic_batch_bounds_overflow_change_nothing() {
    let ts = square_wall_tileset(AutoTileMode::Sides);
    let mut map = make_map(TilemapProjection::Orthogonal);
    map.set_auto_tile(Vector2Int::ZERO, 0, 0, &ts).unwrap();
    let snapshot_bounds = map.cell_bounds();
    let snapshot_tiles = map.tiles().to_vec();

    assert!(matches!(
        map.set_auto_tile(Vector2Int::new(1, 0), 1, 0, &ts),
        Err(AutoTileError::SetOutOfRange { set: 1, count: 1, .. })
    ));
    assert!(matches!(
        map.set_auto_tile(Vector2Int::new(1, 0), 0, 1, &ts),
        Err(AutoTileError::TerrainOutOfRange {
            set: 0,
            terrain: 1,
            count: 1,
            ..
        })
    ));
    // Batch whose last cell overflows i32 bounds must fail atomically with zero changes.
    assert_eq!(
        map.set_auto_tiles(&[Vector2Int::new(1, 0), Vector2Int::new(i32::MAX, 0)], 0, 0, &ts),
        Err(AutoTileError::BoundsOverflow)
    );
    assert_eq!(map.cell_bounds(), snapshot_bounds);
    assert_eq!(map.tiles(), snapshot_tiles.as_slice());

    // Empty set returns NoTile.
    let empty_ts = build_tileset(
        vec![make_set(
            "Empty",
            AutoTileMode::Sides,
            &["Wall"],
            AutoTileTransforms::default(),
        )],
        vec![tile_def(None)],
    );
    assert!(matches!(
        map.set_auto_tile(Vector2Int::new(1, 0), 0, 0, &empty_ts),
        Err(AutoTileError::NoTile { set: 0, terrain: 0, .. })
    ));
    assert_eq!(map.cell_bounds(), snapshot_bounds);
    assert_eq!(map.tiles(), snapshot_tiles.as_slice());
}

proptest! {
    #[test]
    fn proptest_2d_square_and_hex_changed_cells_match_all_neighbors(
        ops in prop::collection::vec((prop::bool::ANY, -3_i32..=3, -3_i32..=3), 1..25),
        hex in prop::bool::ANY,
    ) {
        let mode = AutoTileMode::CornersAndSides;
        let ts = if hex {
            hex_wall_tileset(mode)
        } else {
            square_wall_tileset(mode)
        };
        let mut map = make_map(if hex {
            TilemapProjection::Hexagonal
        } else {
            TilemapProjection::Orthogonal
        });

        for (is_set, x, y) in ops {
            let cell = IVec2::new(x, y);
            if is_set {
                map.set_auto_tile(cell.to_script(), 0, 0, &ts).unwrap();
            } else {
                map.erase_auto_tile(cell.to_script(), 0, &ts).unwrap();
            }

            // Every occupied cell must match all active neighbors in the complete blob tileset.
            let kind = map.grid_kind();
            for by in -4..=4 {
                for bx in -4..=4 {
                    let c = IVec2::new(bx, by);
                    let tile = map.get_tile(c.to_script());
                    if tile.is_empty() {
                        continue;
                    }
                    let p = peering_of(&map, &ts, c, mode);
                    let (neighbors, count) = kind.neighbors(c);
                    let side_count = if hex { 6 } else { 4 };
                    for s in 0..side_count {
                        let expected = (!map.get_tile(neighbors[s].to_script()).is_empty()).then_some(0);
                        prop_assert_eq!(p[s], expected, "side {} mismatch at {}", s, c);
                    }
                    if !hex {
                        for k in 0..4 {
                            let (s1, s2) = enclosing_sides_4(kind, 4 + k);
                            let filled = !map.get_tile(neighbors[s1].to_script()).is_empty()
                                && !map.get_tile(neighbors[s2].to_script()).is_empty()
                                && !map.get_tile(neighbors[4 + k].to_script()).is_empty();
                            let expected = filled.then_some(0);
                            prop_assert_eq!(p[4 + k], expected, "corner {} mismatch at {}", k, c);
                        }
                    }
                    let _ = count;
                }
            }
        }
    }
}
