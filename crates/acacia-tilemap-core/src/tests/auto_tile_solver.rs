use acacia_core::Color;
use glam::{IVec2, Vec2};

use super::*;
use crate::auto_tile::{AutoTileTerrain, AutoTileTransforms};
use crate::grid::{GridKind, GridLayout, Stagger, TilemapStaggerAxis, TilemapStaggerIndex};

fn shared_vertices(a: &[Vec2], b: &[Vec2]) -> Vec<Vec2> {
    a.iter()
        .copied()
        .filter(|va| b.iter().any(|vb| va.distance(*vb) < 1e-3))
        .collect()
}

/// Verify enclosing sides for every corner/vertex slot directly from
/// `GridLayout::outline` geometry on every grid kind.
#[test]
fn enclosing_sides_match_grid_layout_outline_geometry_on_every_grid_kind() {
    let four_sided_kinds = [
        GridKind::Square,
        GridKind::Isometric,
        GridKind::Staggered(Stagger {
            axis: TilemapStaggerAxis::Y,
            index: TilemapStaggerIndex::Odd,
        }),
        GridKind::Staggered(Stagger {
            axis: TilemapStaggerAxis::Y,
            index: TilemapStaggerIndex::Even,
        }),
        GridKind::Staggered(Stagger {
            axis: TilemapStaggerAxis::X,
            index: TilemapStaggerIndex::Odd,
        }),
        GridKind::Staggered(Stagger {
            axis: TilemapStaggerAxis::X,
            index: TilemapStaggerIndex::Even,
        }),
    ];

    for kind in four_sided_kinds {
        let layout = GridLayout::new(kind, Vec2::new(32.0, 24.0), 0.0);
        for cell in [IVec2::ZERO, IVec2::new(1, 0), IVec2::new(0, 1), IVec2::new(-1, -2)] {
            let (neighbors, count) = kind.neighbors(cell);
            assert_eq!(count, 8);
            let cell_outline = layout.outline(cell);
            for corner_slot in 4..8 {
                let diag_outline = layout.outline(neighbors[corner_slot]);
                let corner_verts = shared_vertices(&cell_outline, &diag_outline);
                assert_eq!(
                    corner_verts.len(),
                    1,
                    "{kind:?} cell={cell} corner_slot={corner_slot} must share exactly 1 vertex"
                );
                let vertex = corner_verts[0];

                let (s1, s2) = enclosing_sides_4(kind, corner_slot);
                let mut enclosing_by_geometry = Vec::new();
                for (side_slot, &neighbor) in neighbors.iter().enumerate().take(4) {
                    let side_outline = layout.outline(neighbor);
                    if side_outline.iter().any(|v| v.distance(vertex) < 1e-3) {
                        enclosing_by_geometry.push(side_slot);
                    }
                }
                enclosing_by_geometry.sort_unstable();
                let mut expected = vec![s1, s2];
                expected.sort_unstable();
                assert_eq!(
                    enclosing_by_geometry, expected,
                    "{kind:?} cell={cell} corner_slot={corner_slot} enclosing sides mismatch"
                );
            }
        }
    }

    for axis in [TilemapStaggerAxis::Y, TilemapStaggerAxis::X] {
        for index in [TilemapStaggerIndex::Odd, TilemapStaggerIndex::Even] {
            let kind = GridKind::Hexagonal(Stagger { axis, index });
            let layout = GridLayout::new(kind, Vec2::new(32.0, 32.0), 16.0);
            for cell in [IVec2::ZERO, IVec2::new(1, 0), IVec2::new(0, 1), IVec2::new(-1, -1)] {
                let (neighbors, count) = kind.neighbors(cell);
                assert_eq!(count, 6);
                let cell_outline = layout.outline(cell);
                for vertex_slot in 0..6 {
                    let (s1, s2) = enclosing_sides_hex(vertex_slot);
                    let o1 = layout.outline(neighbors[s1]);
                    let o2 = layout.outline(neighbors[s2]);
                    let shared_c_1 = shared_vertices(&cell_outline, &o1);
                    let triple = shared_vertices(&shared_c_1, &o2);
                    assert_eq!(
                        triple.len(),
                        1,
                        "{kind:?} cell={cell} vertex={vertex_slot} ({s1},{s2}) must meet at 1 unique vertex"
                    );
                }
            }
        }
    }
}

fn make_set(mode: AutoTileMode, count: usize) -> AutoTileSet {
    AutoTileSet {
        name: "Set".into(),
        mode,
        terrains: (0..count)
            .map(|i| AutoTileTerrain {
                name: format!("t{i}"),
                color: Color::WHITE,
            })
            .collect(),
        transforms: AutoTileTransforms::default(),
    }
}

fn boundary_corner_cand(tile_id: u32, corners: [Option<u8>; 4]) -> AutoTileCandidate<u8> {
    AutoTileCandidate {
        tile_id,
        transform: 0,
        is_identity: true,
        terrain: None,
        peering: [None, None, None, None, corners[0], corners[1], corners[2], corners[3]],
        above: None,
        below: None,
        weight: 1.0,
    }
}

#[test]
fn no_tile_check_has_no_single_terrain_exception_for_boundary_sets() {
    let set = make_set(AutoTileMode::Corners, 1);
    let all_none = boundary_corner_cand(0, [None, None, None, None]);
    assert_eq!(
        check_set_and_terrain(&[set], 0, 0, &[all_none], false, false).unwrap_err(),
        AutoTileError::NoTile { set: 0, terrain: 0 }
    );
}

#[test]
fn isolated_boundary_corner_picks_full_terrain_tile_even_when_none_tiles_exist() {
    let set = make_set(AutoTileMode::Corners, 1);
    // Tile 0 has 1 grass corner (matches 3 of 4 None slots); Tile 1 is full grass.
    let one_corner = boundary_corner_cand(0, [Some(0), None, None, None]);
    let full_grass = boundary_corner_cand(1, [Some(0), Some(0), Some(0), Some(0)]);
    let ctx = NeighborContext {
        grid_kind: GridKind::Square,
        mode: AutoTileMode::Corners,
        is_3d: false,
        set_kind: AutoTileSetKind::Boundary,
        is_erase: false,
        is_painted: true,
        painted_terrain: Some(0),
        self_snapshot: CellSnapshot::default(),
        neighbors: [CellSnapshot::default(); 8],
        neighbors_in_batch: [false; 8],
        above: CellSnapshot::default(),
        above_in_batch: false,
        below: CellSnapshot::default(),
        below_in_batch: false,
    };
    let req = compute_requirement(&ctx);
    let cands = [one_corner, full_grass];
    let picked = pick_candidate(
        &cands,
        &req,
        &PickParams {
            set_def: &set,
            set_kind: AutoTileSetKind::Boundary,
            is_hex: false,
            is_3d: false,
            map_seed: 0,
            set: 0,
            cell: [0, 0, 0],
        },
    )
    .expect("pick candidate");
    assert_eq!(
        picked.tile_id, 1,
        "isolated painted corner cell must pick full terrain tile"
    );
}

#[test]
fn isolated_boundary_side_road_picks_dead_end_over_four_way_junction() {
    let set = make_set(AutoTileMode::Sides, 1);
    let dead_end = AutoTileCandidate {
        tile_id: 0,
        transform: 0,
        is_identity: true,
        terrain: None,
        peering: [Some(0), None, None, None, None, None, None, None],
        above: None,
        below: None,
        weight: 1.0,
    };
    let cross = AutoTileCandidate {
        tile_id: 1,
        transform: 0,
        is_identity: true,
        terrain: None,
        peering: [Some(0), Some(0), Some(0), Some(0), None, None, None, None],
        above: None,
        below: None,
        weight: 1.0,
    };
    let ctx = NeighborContext {
        grid_kind: GridKind::Square,
        mode: AutoTileMode::Sides,
        is_3d: false,
        set_kind: AutoTileSetKind::Boundary,
        is_erase: false,
        is_painted: true,
        painted_terrain: Some(0),
        self_snapshot: CellSnapshot::default(),
        neighbors: [CellSnapshot::default(); 8],
        neighbors_in_batch: [false; 8],
        above: CellSnapshot::default(),
        above_in_batch: false,
        below: CellSnapshot::default(),
        below_in_batch: false,
    };
    let req = compute_requirement(&ctx);
    let cands = [dead_end, cross];
    let picked = pick_candidate(
        &cands,
        &req,
        &PickParams {
            set_def: &set,
            set_kind: AutoTileSetKind::Boundary,
            is_hex: false,
            is_3d: false,
            map_seed: 0,
            set: 0,
            cell: [0, 0, 0],
        },
    )
    .expect("pick candidate");
    assert_eq!(picked.tile_id, 0, "isolated painted road cell must pick dead end");
}

#[test]
fn two_by_one_dirt_strip_neighbor_agrees_on_shared_corners_when_one_cell_painted_grass() {
    let set = make_set(AutoTileMode::Corners, 2);
    // All 16 {Dirt=0, Grass=1} corner combinations.
    let mut cands = Vec::new();
    for mask in 0_u32..16 {
        let c = |bit: u32| Some(u8::from((mask >> bit) & 1 != 0));
        cands.push(boundary_corner_cand(mask, [c(0), c(1), c(2), c(3)]));
    }
    // Cell (1, 0) was all-Dirt; its West neighbor (0, 0) is painted Grass=1.
    let dirt_snap = CellSnapshot {
        in_set: true,
        terrain: None,
        peering: [None, None, None, None, Some(0), Some(0), Some(0), Some(0)],
        above: None,
        below: None,
    };
    let mut neighbors = [CellSnapshot::default(); 8];
    neighbors[2] = dirt_snap; // West = (0, 0)
    let mut neighbors_in_batch = [false; 8];
    neighbors_in_batch[2] = true;

    let ctx = NeighborContext {
        grid_kind: GridKind::Square,
        mode: AutoTileMode::Corners,
        is_3d: false,
        set_kind: AutoTileSetKind::Boundary,
        is_erase: false,
        is_painted: false,
        painted_terrain: Some(1),
        self_snapshot: dirt_snap,
        neighbors,
        neighbors_in_batch,
        above: CellSnapshot::default(),
        above_in_batch: false,
        below: CellSnapshot::default(),
        below_in_batch: false,
    };
    let req = compute_requirement(&ctx);
    let picked = pick_candidate(
        &cands,
        &req,
        &PickParams {
            set_def: &set,
            set_kind: AutoTileSetKind::Boundary,
            is_hex: false,
            is_3d: false,
            map_seed: 0,
            set: 0,
            cell: [1, 0, 0],
        },
    )
    .expect("pick candidate");
    // NE=Dirt(0), NW=Grass(1), SW=Grass(1), SE=Dirt(0)
    assert_eq!(picked.peering[4..8], [Some(0), Some(1), Some(1), Some(0)]);
}
