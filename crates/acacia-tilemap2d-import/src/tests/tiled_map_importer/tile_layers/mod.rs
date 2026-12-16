use super::*;

#[test]
fn projection_matches_supported_tiled_orientations() {
    assert_eq!(
        projection_for_orientation(Orientation::Orthogonal).unwrap(),
        TilemapProjection::Orthogonal
    );
    assert_eq!(
        projection_for_orientation(Orientation::Isometric).unwrap(),
        TilemapProjection::Isometric
    );
}

#[test]
fn unsupported_tiled_orientations_fail() {
    assert!(projection_for_orientation(Orientation::Staggered).is_err());
    assert!(projection_for_orientation(Orientation::Hexagonal).is_err());
}

#[test]
fn orthogonal_rows_reverse_but_isometric_rows_do_not() {
    let orthogonal: Vec<usize> = (0..3)
        .map(|row| source_row_for_output(Orientation::Orthogonal, 3, row))
        .collect();
    let isometric: Vec<usize> = (0..3)
        .map(|row| source_row_for_output(Orientation::Isometric, 3, row))
        .collect();

    assert_eq!(orthogonal, vec![2, 1, 0]);
    assert_eq!(isometric, vec![0, 1, 2]);
}
