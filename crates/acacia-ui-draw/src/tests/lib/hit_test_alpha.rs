// `hit-test-alpha` lets the pointer through an image where its picture is
// clearer than a threshold. These tests pin that the alpha is the image's own,
// read at the texel drawn under the pointer -- through the fit and through the
// element's transform -- that a box the fit leaves bare is not hit, and that
// an image whose alpha is not known yet is hit by its box.

use crate::test_support::hit_test_alpha::{TEXELS, picked, strip_doc};

#[test]
fn the_pointer_passes_through_an_image_where_it_is_clearer_than_asked() {
    crate::test_support::hit_test_alpha::the_pointer_passes_through_an_image_where_it_is_clearer_than_asked();
}

#[test]
fn an_image_whose_alpha_is_not_known_yet_is_hit_by_its_box() {
    let (mut world, entity) = input_canvas(&strip_doc("-acacia-hit-test-alpha: 0.5;"), 100, 100);
    ui_paint_system(&mut world);

    assert!(
        world
            .resource::<acacia_ui_paint::UIImageCoverage>()
            .is_wanted("strip.png"),
        "painting it asked for its mask"
    );
    assert_eq!(picked(&world, entity, &TEXELS[3..]), ["#picture"]);
}

#[test]
fn the_alpha_is_read_through_the_fit_and_the_transform() {
    crate::test_support::hit_test_alpha::the_alpha_is_read_through_the_fit_and_the_transform();
}
