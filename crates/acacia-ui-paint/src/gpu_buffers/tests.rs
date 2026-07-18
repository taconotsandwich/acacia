use super::*;

#[test]
fn view_matrix_key_tracks_bitwise_matrix_changes() {
    let first = orthographic_2d(800.0, 600.0);
    let same = orthographic_2d(800.0, 600.0);
    let resized = orthographic_2d(1024.0, 600.0);

    assert_eq!(view_matrix_key(&first), view_matrix_key(&same));
    assert_ne!(view_matrix_key(&first), view_matrix_key(&resized));
}

#[test]
fn cache_bytes_changed_skips_identical_payloads() {
    let mut cache = Vec::new();
    assert!(cache_bytes_changed(&mut cache, &[1, 2, 3]));
    assert!(!cache_bytes_changed(&mut cache, &[1, 2, 3]));
    assert!(cache_bytes_changed(&mut cache, &[1, 2, 4]));
    assert_eq!(cache, vec![1, 2, 4]);
}
