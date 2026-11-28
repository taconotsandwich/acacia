//! What `font-size-fit` shapes: the largest size in its range, in half-pixel
//! steps, at which the text's line fits its box, or the smallest when none
//! does.

use super::*;

#[test]
fn a_fitted_line_takes_the_largest_size_that_fits_its_box() {
    let fitted = shape("font-size-fit: 8px 64px;", "Fitted title", 120);
    let size = shaped_size(&fitted);
    assert!(
        (8.0..64.0).contains(&size) && (size * 2.0).fract() == 0.0,
        "a half-pixel step below the largest size: {size}"
    );
    assert!(fitted.width <= 120.0, "the line fits: {}", fitted.width);
    let larger = shape(
        &format!("font-size: {}px;", size + 0.5),
        "Fitted title",
        120,
    );
    assert!(
        larger.width > 120.0,
        "half a pixel larger would not fit: {} at {}px",
        larger.width,
        size + 0.5
    );
}

#[test]
fn a_line_that_fits_at_the_largest_size_is_shaped_at_it() {
    let fitted = shape("font-size-fit: 8px 32px;", "Hi", 300);
    let plain = shape("font-size: 32px;", "Hi", 300);
    assert_eq!(shaped_size(&fitted), 32.0);
    assert_eq!(fitted.width, plain.width);
    assert_eq!(fitted.height, plain.height);
}

#[test]
fn a_line_too_wide_at_the_smallest_size_is_shaped_at_it() {
    let fitted = shape("font-size-fit: 8px 32px;", "A much longer title", 20);
    assert_eq!(shaped_size(&fitted), 8.0);
    assert!(fitted.width > 20.0, "nothing smaller is tried");
}

#[test]
fn without_a_range_the_text_shapes_at_its_font_size() {
    let plain = shape("", "Fitted title", 20);
    assert_eq!(shaped_size(&plain), 16.0);
    assert_eq!(
        shaped_size(&shape("font-size-fit: none;", "Fitted title", 20)),
        16.0
    );
}

/// The fit is taken against the box, so a box that narrows refits its text
/// rather than reusing the shape it measured at the old width.
#[test]
fn a_narrower_box_refits_its_text() {
    let (mut world, entity) = fitted_canvas("font-size-fit: 8px 64px;", "Fitted title", 200);
    let wide = text_shape(&world, entity);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).expect("the canvas is mounted");
        let node = state.find_authored_node("t").expect("the div is authored");
        set_inline_style_property(state, node, "width", &px_value(100.0));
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

use crate::test_support::systems::font_size_fit::{fitted_canvas, shape, shaped_size, text_shape};
