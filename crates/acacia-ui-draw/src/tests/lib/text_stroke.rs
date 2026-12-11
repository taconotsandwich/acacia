//! What `-webkit-text-stroke` and `-webkit-text-fill-color` paint: a fill
//! quad (in `-webkit-text-fill-color`, falling back to `color`), then a second
//! quad for every glyph in the stroke colour, drawn after every fill of its
//! line and reaching past the fill on each side.

use super::*;
use crate::test_support::text_stroke::{GREEN, RED, painted_glyphs, stroked_canvas};

#[test]
fn unstroked_text_paints_one_quad_per_glyph() {
    let (world, _) = stroked_canvas("");
    let quads = painted_glyphs(&world);
    assert_eq!(quads.len(), 2, "two glyphs, no stroke: {quads:?}");
    assert!(quads.iter().all(|quad| quad.color == RED));
}

#[test]
fn a_stroke_paints_over_every_fill_and_reaches_past_it() {
    crate::test_support::text_stroke::a_stroke_paints_over_every_fill_and_reaches_past_it();
}

#[test]
fn a_stroke_with_no_colour_of_its_own_takes_the_text_colour() {
    let (world, _) = stroked_canvas("-webkit-text-stroke-width: 2px;");
    let quads = painted_glyphs(&world);
    assert_eq!(quads.len(), 4);
    assert!(quads.iter().all(|quad| quad.color == RED));
}

/// `-webkit-text-fill-color` paints the glyph fill separately from `color`,
/// so `-webkit-text-stroke-color: currentcolor` still reads `color`, and a
/// transparent fill paints only the stroke.
#[test]
fn text_fill_color_separates_glyph_fill_from_currentcolor_stroke() {
    let (world, _) = stroked_canvas("-webkit-text-fill-color: #00ff00; -webkit-text-stroke-width: 2px;");
    let quads = painted_glyphs(&world);
    assert_eq!(quads.len(), 4);
    assert!(quads[..2].iter().all(|quad| quad.color == GREEN));
    assert!(quads[2..].iter().all(|quad| quad.color == RED));

    let (world, _) = stroked_canvas("-webkit-text-fill-color: transparent; -webkit-text-stroke: 2px #00ff00;");
    let quads = painted_glyphs(&world);
    assert_eq!(quads.len(), 2, "transparent fill omits fill quads: {quads:?}");
    assert!(quads.iter().all(|quad| quad.color == GREEN));
}

/// A stroke costs no layout, so widening it changes nothing the shape holds;
/// the bitmaps are placed again from the shape already there.
#[test]
fn a_new_stroke_width_places_new_stroke_bitmaps_from_the_same_shape() {
    let (mut world, entity) = stroked_canvas("-webkit-text-stroke: 1px #00ff00;");
    let narrow = painted_glyphs(&world)[2];

    let restroke = |world: &mut World, class: &str| {
        {
            let store = world.resource_mut::<UiDocumentStore>();
            let state = store.get_mut(entity).expect("the canvas is mounted");
            let node = state.find_authored_node("t").expect("the div is authored");
            assert!(state.live_node_mut(node).unwrap().write_class(class, true));
        }
        ui_style_resolution_system(world);
        ui_layout_system(world);
        ui_text_shaping_system(world);
        ui_paint_system(world);
        painted_glyphs(world)
    };

    let wide = restroke(&mut world, "wide");
    assert_eq!(wide.len(), 4);
    assert!(
        wide[2].size[0] >= narrow.size[0] + 4.0,
        "a 6px pen reaches further than a 1px one: {:?} against {:?}",
        wide[2],
        narrow
    );
    assert_eq!(
        restroke(&mut world, "zero").len(),
        2,
        "a zero-width stroke paints no quad"
    );
}
