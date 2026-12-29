use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Cell(i32, i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Box2(Cell, Cell);

struct GridTargeting;

impl TilemapTargeting<Cell> for GridTargeting {
    type Pointer = Option<Cell>;
    type Bounds = Box2;

    fn target(&self, pointer: &Self::Pointer, _mode: TilemapPaintMode) -> Option<Cell> {
        *pointer
    }

    fn bounds_from_corners(&self, origin: Cell, corner: Cell) -> Option<Self::Bounds> {
        Some(Box2(
            Cell(origin.0.min(corner.0), origin.1.min(corner.1)),
            Cell(origin.0.max(corner.0), origin.1.max(corner.1)),
        ))
    }
}

#[test]
fn secondary_button_turns_paint_into_erase_without_changing_other_modes() {
    assert_eq!(
        TilemapStroke::<Cell, Box2, u8>::effective_mode(TilemapPaintMode::Paint, true),
        TilemapPaintMode::Erase
    );
    assert_eq!(
        TilemapStroke::<Cell, Box2, u8>::effective_mode(TilemapPaintMode::Paint, false),
        TilemapPaintMode::Paint
    );
    assert_eq!(
        TilemapStroke::<Cell, Box2, u8>::effective_mode(TilemapPaintMode::BoxFill, true),
        TilemapPaintMode::BoxFill
    );
    assert_eq!(
        TilemapStroke::<Cell, Box2, u8>::effective_mode(TilemapPaintMode::AutoTile, true),
        TilemapPaintMode::AutoTile
    );
}

#[test]
fn paint_stroke_collects_cells_in_deterministic_order_and_keeps_committed_preview() {
    let mut stroke = TilemapStroke::<Cell, Box2, u8>::new();
    let targeting = GridTargeting;
    assert_eq!(
        stroke.begin_with_targeting(&targeting, &Some(Cell(2, 0)), TilemapPaintMode::Paint, 7, -1, -1, 3),
        Some(Cell(2, 0))
    );
    assert!(stroke.is_active());
    stroke.drag_with_targeting(&targeting, &Some(Cell(0, 1)));
    stroke.drag_with_targeting(&targeting, &Some(Cell(2, 0)));
    let active_preview = stroke.preview().expect("active stroke preview");
    assert!(active_preview.active);
    assert_eq!(
        active_preview.cells.iter().copied().collect::<Vec<_>>(),
        vec![Cell(0, 1), Cell(2, 0)]
    );

    let snapshot = stroke.finish().expect("completed stroke snapshot");
    assert!(!stroke.is_active());
    assert_eq!(snapshot.mode, TilemapPaintMode::Paint);
    assert_eq!(snapshot.tile_id, 7);
    assert_eq!(snapshot.transform, 3);
    assert_eq!(
        snapshot.cells.iter().copied().collect::<Vec<_>>(),
        vec![Cell(0, 1), Cell(2, 0)]
    );
    assert_eq!(snapshot.box_bounds, None);

    let committed_preview = stroke.preview().expect("committed preview remains after finish");
    assert!(!committed_preview.active);
    assert_eq!(committed_preview.cells.len(), 2);

    stroke.clear_committed_preview();
    assert!(stroke.preview().is_none());
}

#[test]
fn box_stroke_tracks_inclusive_bounds_and_cancel_discards_without_commit() {
    let mut stroke = TilemapStroke::<Cell, Box2, u8>::new();
    let targeting = GridTargeting;
    assert!(
        stroke
            .begin_with_targeting(&targeting, &Some(Cell(1, 1)), TilemapPaintMode::Pick, 7, -1, -1, 0)
            .is_none()
    );
    assert!(!stroke.is_active());

    assert_eq!(
        stroke.begin_with_targeting(&targeting, &Some(Cell(3, 2)), TilemapPaintMode::BoxFill, 9, -1, -1, 5),
        Some(Cell(3, 2))
    );
    stroke.drag_with_targeting(&targeting, &Some(Cell(1, 4)));
    assert_eq!(stroke.box_origin(), Some(&Cell(3, 2)));
    assert_eq!(stroke.box_corner(), Some(&Cell(1, 4)));
    let preview = stroke.preview().expect("active box preview");
    assert_eq!(preview.box_bounds, Some(&Box2(Cell(1, 2), Cell(3, 4))));

    stroke.cancel();
    assert!(!stroke.is_active());
    assert!(stroke.finish().is_none());

    assert_eq!(
        stroke.begin_with_targeting(&targeting, &Some(Cell(0, 0)), TilemapPaintMode::BoxErase, -1, -1, -1, 0),
        Some(Cell(0, 0))
    );
    stroke.drag_with_targeting(&targeting, &Some(Cell(2, 1)));
    let snapshot = stroke.finish().expect("box erase snapshot");
    assert_eq!(snapshot.mode, TilemapPaintMode::BoxErase);
    assert_eq!(snapshot.box_bounds, Some(Box2(Cell(0, 0), Cell(2, 1))));
    assert!(snapshot.cells.is_empty());
}
