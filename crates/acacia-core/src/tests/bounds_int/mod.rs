use super::*;
use crate::{RectInt, Vector2Int};
use alloc::string::ToString;
use alloc::vec::Vec;

fn bounds(x: i32, y: i32, z: i32, w: i32, h: i32, d: i32) -> BoundsInt {
    BoundsInt::new(Vector3Int::new(x, y, z), Vector3Int::new(w, h, d))
}

/// A box one cell deep at `z` answers every query as the rectangle with the
/// same x and y does.
#[test]
fn bounds_int_matches_rect_int_semantics_in_three_axes() {
    let rect = RectInt::new(Vector2Int::new(-2, 1), Vector2Int::new(3, 2));
    let slab = bounds(-2, 1, 4, 3, 2, 1);
    let lift = |cell: Vector2Int| Vector3Int::new(cell.x, cell.y, 4);

    assert_eq!(slab.min(), lift(rect.min()));
    assert_eq!(slab.max(), lift(rect.max()) + Vector3Int::FORWARD);
    assert_eq!(slab.cell_count(), rect.cell_count());
    assert_eq!(
        slab.cells().collect::<Vec<_>>(),
        rect.cells().map(lift).collect::<Vec<_>>()
    );
    for cell in RectInt::new(Vector2Int::new(-4, -1), Vector2Int::new(7, 6)).cells() {
        assert_eq!(slab.contains(lift(cell)), rect.contains(cell), "{cell}");
        assert_eq!(slab.index_of(lift(cell)), rect.index_of(cell), "{cell}");
    }
    for cell in [Vector2Int::new(-5, 9), Vector2Int::new(0, 2), Vector2Int::new(6, -3)] {
        assert_eq!(
            slab.encapsulate(lift(cell)).map(|b| (b.position(), b.size())),
            rect.encapsulate(cell)
                .map(|r| (lift(r.position()), Vector3Int::new(r.size().x, r.size().y, 1))),
            "{cell}"
        );
    }
    let other = RectInt::new(Vector2Int::new(-1, 2), Vector2Int::new(5, 5));
    let other_slab = bounds(-1, 2, 4, 5, 5, 1);
    let shared = rect.intersect(other);
    assert_eq!(
        slab.intersect(other_slab),
        BoundsInt::new(
            lift(shared.position()),
            Vector3Int::new(shared.size().x, shared.size().y, 1)
        )
    );
}

#[test]
fn max_is_exclusive_on_z_too() {
    let b = bounds(0, 0, -1, 2, 2, 2);
    assert!(b.contains(Vector3Int::new(1, 1, -1)));
    assert!(b.contains(Vector3Int::new(1, 1, 0)));
    assert!(!b.contains(Vector3Int::new(1, 1, 1)));
    assert!(!b.contains(Vector3Int::new(1, 1, -2)));
    assert_eq!(b.cell_count(), 8);
}

#[test]
fn unrepresentable_boxes_are_refused() {
    assert_eq!(BoundsInt::try_new(Vector3Int::ZERO, Vector3Int::new(1, 1, -1)), None);
    assert_eq!(
        BoundsInt::try_new(Vector3Int::new(0, 0, i32::MAX), Vector3Int::ONE),
        None
    );
    assert_eq!(
        BoundsInt::try_from_min_max(Vector3Int::new(0, 0, i32::MIN), Vector3Int::ONE),
        None
    );
    assert_eq!(
        BoundsInt::try_from_min_max(Vector3Int::new(0, 0, 2), Vector3Int::ONE),
        None
    );
    assert_eq!(
        BoundsInt::try_from_min_max(Vector3Int::new(-1, 2, 3), Vector3Int::new(1, 5, 4)),
        Some(bounds(-1, 2, 3, 2, 3, 1))
    );
}

#[test]
#[should_panic(expected = "BoundsInt(0, 0, 0, 1, 1, -1) is not representable")]
fn new_panics_on_a_negative_size() {
    let _ = bounds(0, 0, 0, 1, 1, -1);
}

#[test]
fn cells_are_x_fastest_then_y_then_z_and_match_index_of() {
    let b = bounds(-1, 0, 5, 2, 2, 2);
    let cells: Vec<Vector3Int> = b.cells().collect();
    assert_eq!(cells.len(), b.cell_count());
    for (index, cell) in cells.iter().enumerate() {
        assert_eq!(b.index_of(*cell), Some(index));
    }
    assert_eq!(cells[1], Vector3Int::new(0, 0, 5));
    assert_eq!(cells[2], Vector3Int::new(-1, 1, 5));
    assert_eq!(cells[4], Vector3Int::new(-1, 0, 6));
    assert_eq!(b.index_of(Vector3Int::new(0, 0, 7)), None);
}

#[test]
fn encapsulate_grows_on_z_and_refuses_overflow() {
    assert_eq!(
        BoundsInt::default().encapsulate(Vector3Int::new(-4, 7, 2)),
        Some(bounds(-4, 7, 2, 1, 1, 1))
    );
    let b = bounds(0, 0, 0, 2, 2, 2);
    assert_eq!(
        b.encapsulate(Vector3Int::new(1, 4, -3)),
        Some(bounds(0, 0, -3, 2, 5, 5))
    );
    assert_eq!(b.encapsulate(Vector3Int::new(0, 0, i32::MAX)), None);
    assert_eq!(b.encapsulate(Vector3Int::new(0, 0, i32::MIN)), None);
}

#[test]
fn intersect_keeps_the_shared_cells() {
    let b = bounds(0, 0, 0, 4, 3, 2);
    assert_eq!(b.intersect(bounds(2, 1, 1, 5, 5, 5)), bounds(2, 1, 1, 2, 2, 1));
    assert_eq!(b.intersect(bounds(0, 0, 2, 2, 2, 2)), BoundsInt::default());
    assert_eq!(b.intersect(bounds(1, 1, 1, 2, 2, 0)), BoundsInt::default());
}

#[test]
fn empty_boxes_hold_no_cell() {
    let b = bounds(3, 3, 3, 2, 5, 0);
    assert!(b.is_empty());
    assert_eq!(b.cell_count(), 0);
    assert!(!b.contains(Vector3Int::new(3, 3, 3)));
    assert_eq!(b.cells().count(), 0);
}

#[test]
fn display_matches_the_managed_to_string() {
    assert_eq!(bounds(-1, 2, 3, 4, 5, 6).to_string(), "BoundsInt(-1, 2, 3, 4, 5, 6)");
}

#[test]
fn serde_round_trips_and_rejects_unrepresentable_values() {
    let b = bounds(-1, 2, 3, 4, 5, 6);
    let encoded = toml::to_string(&b).expect("serialize BoundsInt");
    let decoded: BoundsInt = toml::from_str(&encoded).expect("deserialize BoundsInt");
    assert_eq!(decoded, b);

    let negative = toml::from_str::<BoundsInt>("position = [0, 0, 0]\nsize = [1, 2, -1]");
    assert!(negative.is_err());

    let overflow = toml::from_str::<BoundsInt>(&alloc::format!("position = [0, 0, {}]\nsize = [1, 1, 1]", i32::MAX));
    assert!(overflow.is_err());
}

#[test]
fn from_min_max_takes_an_exclusive_max_corner() {
    let corner = Vector3Int::new(1, 5, 4);
    assert_eq!(
        BoundsInt::from_min_max(Vector3Int::new(-1, 2, 3), corner),
        bounds(-1, 2, 3, 2, 3, 1)
    );
}

#[test]
#[should_panic(expected = "BoundsInt from (0, 0, 2) to (1, 1, 1) is not representable")]
fn from_min_max_panics_when_the_corners_are_swapped() {
    BoundsInt::from_min_max(Vector3Int::new(0, 0, 2), Vector3Int::ONE);
}
