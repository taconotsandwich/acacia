use super::*;
use alloc::string::ToString;
use alloc::vec::Vec;

fn rect(x: i32, y: i32, w: i32, h: i32) -> RectInt {
    RectInt::new(Vector2Int::new(x, y), Vector2Int::new(w, h))
}

#[test]
fn max_is_exclusive_and_contains_follows_it() {
    let r = rect(-2, 1, 3, 2);
    assert_eq!(r.min(), Vector2Int::new(-2, 1));
    assert_eq!(r.max(), Vector2Int::new(1, 3));
    assert!(r.contains(Vector2Int::new(-2, 1)));
    assert!(r.contains(Vector2Int::new(0, 2)));
    assert!(!r.contains(Vector2Int::new(1, 2)));
    assert!(!r.contains(Vector2Int::new(0, 3)));
    assert!(!r.contains(Vector2Int::new(-3, 1)));
    assert_eq!(r.cell_count(), 6);
}

#[test]
fn unrepresentable_rectangles_are_refused() {
    assert_eq!(RectInt::try_new(Vector2Int::ZERO, Vector2Int::new(-1, 1)), None);
    assert_eq!(RectInt::try_new(Vector2Int::new(i32::MAX, 0), Vector2Int::ONE), None);
    assert_eq!(
        RectInt::try_from_min_max(Vector2Int::new(i32::MIN, 0), Vector2Int::new(1, 1)),
        None
    );
    assert_eq!(
        RectInt::try_from_min_max(Vector2Int::new(2, 0), Vector2Int::new(1, 1)),
        None
    );
    assert_eq!(
        RectInt::try_from_min_max(Vector2Int::new(-1, 2), Vector2Int::new(1, 5)),
        Some(rect(-1, 2, 2, 3))
    );
}

#[test]
#[should_panic(expected = "RectInt(0, 0, -1, 1) is not representable")]
fn new_panics_on_a_negative_size() {
    let _ = rect(0, 0, -1, 1);
}

#[test]
fn index_of_is_row_major_and_matches_cells() {
    let r = rect(-1, -1, 3, 2);
    let cells: Vec<Vector2Int> = r.cells().collect();
    assert_eq!(cells.len(), r.cell_count());
    for (index, cell) in cells.iter().enumerate() {
        assert_eq!(r.index_of(*cell), Some(index));
    }
    assert_eq!(cells[1], Vector2Int::new(0, -1));
    assert_eq!(r.index_of(Vector2Int::new(2, 0)), None);
}

#[test]
fn encapsulate_grows_to_hold_the_cell() {
    assert_eq!(
        RectInt::default().encapsulate(Vector2Int::new(-4, 7)),
        Some(rect(-4, 7, 1, 1))
    );
    let r = rect(0, 0, 2, 2);
    assert_eq!(r.encapsulate(Vector2Int::new(1, 1)), Some(r));
    assert_eq!(r.encapsulate(Vector2Int::new(-3, 4)), Some(rect(-3, 0, 5, 5)));
    assert_eq!(r.encapsulate(Vector2Int::new(i32::MAX, 0)), None);
    assert_eq!(r.encapsulate(Vector2Int::new(i32::MIN, 0)), None);
}

#[test]
fn intersect_keeps_the_shared_cells() {
    let r = rect(0, 0, 4, 3);
    assert_eq!(r.intersect(rect(2, 1, 5, 5)), rect(2, 1, 2, 2));
    assert_eq!(r.intersect(rect(-1, -1, 6, 6)), r);
    assert_eq!(r.intersect(rect(4, 0, 2, 2)), RectInt::default());
    assert_eq!(r.intersect(rect(1, 1, 0, 2)), RectInt::default());
    assert_eq!(
        rect(i32::MAX - 1, 0, 1, 1).intersect(rect(i32::MIN, 0, 1, 1)),
        RectInt::default()
    );
}

#[test]
fn empty_rectangles_hold_no_cell() {
    for r in [rect(3, 3, 0, 5), rect(3, 3, 5, 0)] {
        assert!(r.is_empty());
        assert_eq!(r.cell_count(), 0);
        assert!(!r.contains(Vector2Int::new(3, 3)));
        assert_eq!(r.cells().count(), 0);
    }
}

#[test]
fn display_matches_the_managed_to_string() {
    assert_eq!(rect(-1, 2, 3, 4).to_string(), "RectInt(-1, 2, 3, 4)");
}

#[test]
fn serde_round_trips_and_rejects_unrepresentable_values() {
    let r = rect(-2, 5, 10, 20);
    let encoded = toml::to_string(&r).expect("serialize RectInt");
    let decoded: RectInt = toml::from_str(&encoded).expect("deserialize RectInt");
    assert_eq!(decoded, r);

    let negative = toml::from_str::<RectInt>("position = [0, 0]\nsize = [-1, 2]");
    assert!(negative.is_err());

    let overflow = toml::from_str::<RectInt>(&alloc::format!("position = [{}, 0]\nsize = [1, 1]", i32::MAX));
    assert!(overflow.is_err());
}

#[test]
fn from_min_max_takes_an_exclusive_max_corner() {
    let corner = Vector2Int::new(1, 5);
    assert_eq!(RectInt::from_min_max(Vector2Int::new(-1, 2), corner), rect(-1, 2, 2, 3));
}

#[test]
#[should_panic(expected = "RectInt from (2, 0) to (1, 1) is not representable")]
fn from_min_max_panics_when_the_corners_are_swapped() {
    RectInt::from_min_max(Vector2Int::new(2, 0), Vector2Int::ONE);
}
