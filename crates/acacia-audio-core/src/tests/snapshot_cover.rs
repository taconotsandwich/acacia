use super::*;

#[test]
fn an_empty_cover_shows_the_base() {
    let cover = SnapshotCover::default();
    assert_eq!(cover.over(3.0), 3.0);
    assert_eq!(cover.covered(), 0.0);
}

#[test]
fn each_layer_takes_its_weight_from_what_the_layers_above_leave() {
    let mut cover = SnapshotCover::default();
    assert!(cover.lay(8.0, 0.25));
    assert_eq!(cover.covered(), 0.25);
    assert_eq!(cover.over(4.0), 8.0 * 0.25 + 4.0 * 0.75);
    assert!(!cover.lay(-2.0, 1.0));
    assert_eq!(cover.covered(), 1.0);
    assert_eq!(cover.over(100.0), 8.0 * 0.25 - 2.0 * 0.75);
    assert!(!cover.lay(50.0, 1.0));
    assert_eq!(cover.over(100.0), 0.5);
}

#[test]
fn a_falling_layer_under_a_rising_one_sums_to_a_straight_crossfade() {
    for rising in [0.0, 0.25, 0.5, 1.0] {
        let mut cover = SnapshotCover::default();
        cover.lay(2.0, rising);
        cover.lay(-2.0, 1.0 - rising);
        assert_eq!(cover.covered(), 1.0, "{rising}");
        assert_eq!(cover.over(10.0), 2.0 * rising - 2.0 * (1.0 - rising), "{rising}");
    }
}
