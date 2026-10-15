use super::straight_alpha;

#[test]
fn overlays_reach_the_image_source_with_straight_alpha() {
    let premultiplied = vec![
        24, 87, 77, 168, 37, 131, 118, 255, 9, 9, 9, 0, 200, 0, 0, 100,
    ];

    let straight = straight_alpha(premultiplied);

    assert_eq!(
        straight,
        [36, 132, 117, 168, 37, 131, 118, 255, 9, 9, 9, 0, 255, 0, 0, 100]
    );
}
