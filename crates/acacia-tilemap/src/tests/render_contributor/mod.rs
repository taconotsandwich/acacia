use super::*;

#[test]
fn contributor_has_tilemap_identity() {
    assert_eq!(TILEMAP_DRAW_CONTRIBUTOR.id(), "acacia::tilemap");
}
