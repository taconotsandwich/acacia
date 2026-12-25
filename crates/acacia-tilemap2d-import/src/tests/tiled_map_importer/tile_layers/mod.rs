use super::*;

#[test]
fn projection_matches_every_tiled_orientation() {
    assert_eq!(
        projection_for_orientation(Orientation::Orthogonal),
        TilemapProjection::Orthogonal
    );
    assert_eq!(
        projection_for_orientation(Orientation::Isometric),
        TilemapProjection::Isometric
    );
    assert_eq!(
        projection_for_orientation(Orientation::Staggered),
        TilemapProjection::Staggered
    );
    assert_eq!(
        projection_for_orientation(Orientation::Hexagonal),
        TilemapProjection::Hexagonal
    );
}

#[test]
fn orthogonal_rows_reverse_but_down_screen_rows_do_not() {
    let rows = |orientation| -> Vec<usize> { (0..3).map(|row| source_row_for_output(orientation, 3, row)).collect() };

    assert_eq!(rows(Orientation::Orthogonal), vec![2, 1, 0]);
    for orientation in [Orientation::Isometric, Orientation::Staggered, Orientation::Hexagonal] {
        assert_eq!(rows(orientation), vec![0, 1, 2], "{orientation:?}");
    }
}
