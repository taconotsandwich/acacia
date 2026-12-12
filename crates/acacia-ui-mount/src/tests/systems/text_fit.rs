//! What `text-fit` shapes: the largest size in its range, in half-pixel
//! steps, at which the text's line fits its box, or the lower bound when none
//! does.

use super::*;
use crate::test_support::systems::text_fit::{fitted_canvas, shape, shaped_size, text_shape};

#[test]
fn a_fitted_line_takes_the_largest_size_that_fits_its_box() {
    crate::test_support::systems::text_fit::a_fitted_line_takes_the_largest_size_that_fits_its_box();
}

#[test]
fn shrink_never_grows_above_font_size_and_respects_percentage_floor() {
    let fitted = shape("font-size: 32px; text-fit: shrink;", "Hi", 300);
    let plain = shape("font-size: 32px;", "Hi", 300);
    assert_eq!(shaped_size(&fitted), 32.0);
    assert_eq!(fitted.width, plain.width);
    assert_eq!(fitted.height, plain.height);

    let clamped = shape("font-size: 16px; text-fit: shrink 50%;", "A much longer title", 20);
    assert_eq!(shaped_size(&clamped), 8.0);
    assert!(clamped.width > 20.0, "nothing below 50% (8px) is tried");
}

#[test]
fn grow_scales_up_within_limit_and_never_shrinks() {
    let grown = shape("font-size: 16px; text-fit: grow 200%;", "Hi", 300);
    assert_eq!(shaped_size(&grown), 32.0);

    let unbounded = shape("font-size: 16px; text-fit: grow;", "Hi", 120);
    let size = shaped_size(&unbounded);
    assert!(size > 32.0 && unbounded.width <= 120.0, "grew to fit 120px: {size}");

    let overflowing = shape("font-size: 32px; text-fit: grow;", "A much longer title", 20);
    assert_eq!(shaped_size(&overflowing), 32.0, "grow never shrinks");
}

#[test]
fn without_text_fit_the_text_shapes_at_its_font_size() {
    let plain = shape("", "Fitted title", 20);
    assert_eq!(shaped_size(&plain), 16.0);
    assert_eq!(shaped_size(&shape("text-fit: none;", "Fitted title", 20)), 16.0);
}

/// The fit is taken against the box, so a box that narrows refits its text
/// rather than reusing the shape it measured at the old width.
#[test]
fn a_narrower_box_refits_its_text() {
    let (mut world, entity) = fitted_canvas(
        "font-size: 64px; text-fit: shrink consistent 12.5%;",
        "Fitted title",
        200,
    );
    let wide = text_shape(&world, entity);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).expect("the canvas is mounted");
        let node = state.find_authored_node("t").expect("the div is authored");
        assert!(state.live_node_mut(node).unwrap().write_class("narrow", true));
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    let narrow = text_shape(&world, entity);
    assert!(
        shaped_size(&narrow) < shaped_size(&wide),
        "{} is not smaller than {}",
        shaped_size(&narrow),
        shaped_size(&wide)
    );
    assert!(narrow.width <= 100.0, "the line fits: {}", narrow.width);
}
