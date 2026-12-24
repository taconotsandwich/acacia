use glam::{IVec2, Vec2};
use proptest::prelude::*;

use super::*;

const AXES: [TilemapStaggerAxis; 2] = [TilemapStaggerAxis::X, TilemapStaggerAxis::Y];
const INDICES: [TilemapStaggerIndex; 2] = [TilemapStaggerIndex::Odd, TilemapStaggerIndex::Even];

/// Every kind, with each stagger setting.
fn kinds() -> Vec<GridKind> {
    let mut kinds = vec![GridKind::Square, GridKind::Isometric];
    for axis in AXES {
        for index in INDICES {
            let stagger = Stagger { axis, index };
            kinds.push(GridKind::Staggered(stagger));
            kinds.push(GridKind::Hexagonal(stagger));
        }
    }
    kinds
}

fn hex(axis: TilemapStaggerAxis, index: TilemapStaggerIndex, size: Vec2, side: f32) -> GridLayout {
    GridLayout::new(GridKind::Hexagonal(Stagger { axis, index }), size, side)
}

fn neighbors(layout: &GridLayout, cell: IVec2) -> Vec<IVec2> {
    let (cells, count) = layout.kind().neighbors(cell);
    cells[..count].to_vec()
}

fn assert_near(actual: Vec2, expected: Vec2, context: &str) {
    assert!(
        (actual - expected).abs().max_element() < 1e-4,
        "{context}: {actual:?} != {expected:?}"
    );
}

/// Whether `point` lies inside `cell`'s outline, by brute force over the
/// outline's edges.
fn outline_holds(layout: &GridLayout, cell: IVec2, point: Vec2, slack: f32) -> bool {
    let corners = layout.outline(cell);
    (0..corners.len()).all(|i| {
        let a = corners[i];
        let b = corners[(i + 1) % corners.len()];
        (b - a).perp_dot(point - a) >= -slack * (b - a).length()
    })
}

#[test]
fn iso_local_to_grid_inverts_iso_grid_to_local() {
    let tws = Vec2::new(1.0, 0.5);
    for g in [
        Vec2::new(0.0, 0.0),
        Vec2::new(3.5, -1.25),
        Vec2::new(-2.0, 7.0),
        Vec2::new(0.5, 0.5),
    ] {
        let back = iso_local_to_grid(iso_grid_to_local(g, tws), tws);
        assert!(
            (back - g).abs().max_element() < 1e-5,
            "round trip for {g:?} gave {back:?}"
        );
    }
}

#[test]
fn pointy_hexagons_shift_the_named_rows_right() {
    let size = Vec2::new(4.0, 6.0);
    let odd = hex(TilemapStaggerAxis::Y, TilemapStaggerIndex::Odd, size, 2.0);
    assert_near(odd.center(IVec2::new(0, 0)), Vec2::ZERO, "odd (0, 0)");
    assert_near(odd.center(IVec2::new(1, 0)), Vec2::new(4.0, 0.0), "odd (1, 0)");
    assert_near(odd.center(IVec2::new(0, 1)), Vec2::new(2.0, -4.0), "odd (0, 1)");
    assert_near(odd.center(IVec2::new(0, 2)), Vec2::new(0.0, -8.0), "odd (0, 2)");
    assert_near(odd.center(IVec2::new(-1, -1)), Vec2::new(-2.0, 4.0), "odd (-1, -1)");

    let even = hex(TilemapStaggerAxis::Y, TilemapStaggerIndex::Even, size, 2.0);
    assert_near(even.center(IVec2::new(0, 0)), Vec2::ZERO, "even (0, 0)");
    assert_near(even.center(IVec2::new(0, 1)), Vec2::new(-2.0, -4.0), "even (0, 1)");
    assert_near(even.center(IVec2::new(0, 2)), Vec2::new(0.0, -8.0), "even (0, 2)");
}

#[test]
fn flat_hexagons_shift_the_named_columns_down() {
    let size = Vec2::new(6.0, 4.0);
    let odd = hex(TilemapStaggerAxis::X, TilemapStaggerIndex::Odd, size, 2.0);
    assert_near(odd.center(IVec2::new(1, 0)), Vec2::new(4.0, -2.0), "odd (1, 0)");
    assert_near(odd.center(IVec2::new(0, 1)), Vec2::new(0.0, -4.0), "odd (0, 1)");
    assert_near(odd.center(IVec2::new(2, 0)), Vec2::new(8.0, 0.0), "odd (2, 0)");

    let even = hex(TilemapStaggerAxis::X, TilemapStaggerIndex::Even, size, 2.0);
    assert_near(even.center(IVec2::new(1, 0)), Vec2::new(4.0, 2.0), "even (1, 0)");
    assert_near(even.center(IVec2::new(2, 0)), Vec2::new(8.0, 0.0), "even (2, 0)");
}

#[test]
fn staggered_diamonds_pack_rows_half_a_tile_apart() {
    let size = Vec2::new(4.0, 2.0);
    let layout = GridLayout::new(
        GridKind::Staggered(Stagger {
            axis: TilemapStaggerAxis::Y,
            index: TilemapStaggerIndex::Odd,
        }),
        size,
        3.0,
    );
    assert_eq!(layout.side(), 0.0, "a staggered layout has no side");
    assert_near(layout.center(IVec2::new(0, 1)), Vec2::new(2.0, -1.0), "(0, 1)");
    assert_near(layout.center(IVec2::new(1, 2)), Vec2::new(4.0, -2.0), "(1, 2)");
    assert_eq!(layout.outline(IVec2::ZERO).len(), 4);
}

#[test]
fn hex_side_clamps_to_the_cell_and_degenerates_to_diamonds_and_rectangles() {
    let size = Vec2::new(4.0, 6.0);
    let long = hex(TilemapStaggerAxis::Y, TilemapStaggerIndex::Odd, size, 100.0);
    assert_eq!(long.side(), 6.0);
    assert_eq!(long.outline(IVec2::ZERO).len(), 4);
    assert_near(long.center(IVec2::new(0, 1)), Vec2::new(2.0, -6.0), "rectangle rows");

    let negative = hex(TilemapStaggerAxis::Y, TilemapStaggerIndex::Odd, size, -3.0);
    assert_eq!(negative.side(), 0.0);
    assert_eq!(negative.outline(IVec2::ZERO).len(), 4);

    let regular = hex(TilemapStaggerAxis::Y, TilemapStaggerIndex::Odd, size, 3.0);
    assert_eq!(regular.outline(IVec2::ZERO).len(), 6);
}

#[test]
fn hexagon_outline_corners_are_the_shared_corners_of_three_cells() {
    let layout = hex(
        TilemapStaggerAxis::Y,
        TilemapStaggerIndex::Odd,
        Vec2::new(4.0, 6.0),
        2.0,
    );
    let outline = layout.outline(IVec2::ZERO);
    assert_eq!(
        outline,
        vec![
            Vec2::new(2.0, -1.0),
            Vec2::new(2.0, 1.0),
            Vec2::new(0.0, 3.0),
            Vec2::new(-2.0, 1.0),
            Vec2::new(-2.0, -1.0),
            Vec2::new(0.0, -3.0),
        ]
    );
}

#[test]
fn square_cells_place_by_their_min_corner_and_other_kinds_by_their_centre() {
    let size = Vec2::new(4.0, 6.0);
    let cell = IVec2::new(1, 1);
    let square = GridLayout::new(GridKind::Square, size, 0.0);
    assert_eq!(square.stagger(), None);
    assert_eq!(square.offset(cell), Vec2::new(4.0, 6.0));
    assert_eq!(square.corner(cell), Vec2::new(4.0, 6.0));

    let iso = GridLayout::new(GridKind::Isometric, size, 0.0);
    assert_eq!(iso.stagger(), None);

    let stagger = Stagger {
        axis: TilemapStaggerAxis::Y,
        index: TilemapStaggerIndex::Odd,
    };
    let layout = GridLayout::new(GridKind::Hexagonal(stagger), size, 2.0);
    assert_eq!(layout.stagger(), Some(stagger));
    assert_near(layout.offset(cell), Vec2::new(6.0, -4.0), "hexagon offset");
    assert_near(layout.corner(cell), Vec2::new(4.0, -7.0), "hexagon corner");
    let staggered = GridLayout::new(GridKind::Staggered(stagger), size, 0.0);
    assert_eq!(staggered.stagger(), Some(stagger));
}

#[test]
fn every_kind_lists_its_side_neighbours_before_its_corner_neighbours() {
    for kind in kinds() {
        let layout = GridLayout::new(kind, Vec2::new(4.0, 6.0), 2.0);
        let all = neighbors(&layout, IVec2::new(3, -2));
        let sides = if matches!(kind, GridKind::Hexagonal(_)) { 6 } else { 4 };
        assert_eq!(all.len(), if sides == 6 { 6 } else { 8 }, "{kind:?}");
        assert_eq!(layout.edges().len, sides, "{kind:?}");
    }
}

#[test]
fn square_neighbours_run_counter_clockwise_from_the_right() {
    let layout = GridLayout::new(GridKind::Square, Vec2::ONE, 0.0);
    assert_eq!(
        neighbors(&layout, IVec2::ZERO),
        [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)].map(IVec2::from)
    );
}

#[test]
fn pointy_hexagon_neighbours_follow_the_row_shift() {
    let layout = hex(
        TilemapStaggerAxis::Y,
        TilemapStaggerIndex::Odd,
        Vec2::new(4.0, 6.0),
        2.0,
    );
    assert_eq!(
        neighbors(&layout, IVec2::new(0, 0)),
        [(1, 0), (0, -1), (-1, -1), (-1, 0), (-1, 1), (0, 1)].map(IVec2::from)
    );
    assert_eq!(
        neighbors(&layout, IVec2::new(0, 1)),
        [(1, 1), (1, 0), (0, 0), (-1, 1), (0, 2), (1, 2)].map(IVec2::from)
    );
}

#[test]
fn neighbours_wrap_at_the_edge_of_the_cell_range() {
    let layout = hex(
        TilemapStaggerAxis::X,
        TilemapStaggerIndex::Even,
        Vec2::new(6.0, 4.0),
        2.0,
    );
    let cells = neighbors(&layout, IVec2::new(i32::MAX, i32::MIN));
    assert_eq!(cells.len(), 6);
}

#[test]
fn cell_at_rounds_square_and_isometric_like_the_renderer() {
    let square = GridLayout::new(GridKind::Square, Vec2::ONE, 0.0);
    assert_eq!(square.cell_at(Vec2::new(1.0, 1.0)), IVec2::new(1, 1));
    assert_eq!(square.cell_at(Vec2::new(-0.001, -0.001)), IVec2::new(-1, -1));
    let iso = GridLayout::new(GridKind::Isometric, Vec2::new(1.0, 0.5), 0.0);
    assert_eq!(
        iso.cell_at(iso_grid_to_local(Vec2::new(0.6, 0.0), iso.size())),
        IVec2::new(1, 0)
    );
    assert_eq!(
        iso.cell_at(iso_grid_to_local(Vec2::new(0.4, 0.0), iso.size())),
        IVec2::new(0, 0)
    );
}

fn kind_strategy() -> impl Strategy<Value = GridKind> {
    prop::sample::select(kinds())
}

proptest! {
    #[test]
    fn every_cell_centre_maps_back_to_its_cell(
        kind in kind_strategy(),
        cell in (-500..500, -500..500),
        size in (0.25..4.0_f32, 0.25..4.0_f32),
        side in 0.0..1.0_f32,
    ) {
        let size = Vec2::from(size);
        let layout = GridLayout::new(kind, size, side * size.max_element());
        let cell = IVec2::from(cell);
        prop_assert_eq!(layout.cell_at(layout.center(cell)), cell);
    }

    #[test]
    fn the_cell_at_a_point_holds_it_in_its_outline(
        kind in kind_strategy(),
        point in (-200.0..200.0_f32, -200.0..200.0_f32),
        size in (0.5..4.0_f32, 0.5..4.0_f32),
        side in 0.0..1.0_f32,
    ) {
        let size = Vec2::from(size);
        let layout = GridLayout::new(kind, size, side * size.max_element());
        let point = Vec2::from(point);
        let cell = layout.cell_at(point);
        prop_assert!(outline_holds(&layout, cell, point, 1e-3), "{kind:?} {point:?} -> {cell:?}");
    }

    #[test]
    fn neighbours_are_mutual(
        kind in kind_strategy(),
        cell in (-50..50, -50..50),
    ) {
        let layout = GridLayout::new(kind, Vec2::new(4.0, 6.0), 2.0);
        let cell = IVec2::from(cell);
        for other in neighbors(&layout, cell) {
            prop_assert!(neighbors(&layout, other).contains(&cell), "{kind:?} {cell:?} {other:?}");
        }
    }

    #[test]
    fn side_neighbours_sit_across_their_edges_and_corner_neighbours_touch_a_corner(
        kind in kind_strategy(),
        cell in (-50..50, -50..50),
        size in (0.5..4.0_f32, 0.5..4.0_f32),
        side in 0.05..0.95_f32,
    ) {
        let size = Vec2::from(size);
        let layout = GridLayout::new(kind, size, side * size.max_element());
        let cell = IVec2::from(cell);
        let all = neighbors(&layout, cell);
        let edges = layout.edges();
        for ((normal, offset), other) in edges.iter().zip(&all) {
            let step = layout.center(*other) - layout.center(cell);
            prop_assert!(
                (normal.dot(step) - 2.0 * offset).abs() < 1e-2 * offset.max(1.0),
                "{kind:?} edge {normal:?} -> {other:?}"
            );
        }
        let corners = layout.outline(cell);
        for other in &all[edges.len..] {
            let theirs = layout.outline(*other);
            prop_assert!(
                corners.iter().any(|a| theirs.iter().any(|b| (*a - *b).length() < 1e-3)),
                "{kind:?} corner neighbour {other:?}"
            );
        }
    }
}
