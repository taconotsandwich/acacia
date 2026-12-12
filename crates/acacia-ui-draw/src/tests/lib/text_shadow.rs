//! What `text-shadow` paints: a hard shadow is every bitmap the text draws
//! again, moved by the offset and drawn in the shadow's colour before any of
//! the text's own; a blurred one is the drop shadow of a layer holding them.

use crate::test_support::text_shadow::RED;
use crate::test_support::text_shadow::*;

use super::*;

const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

#[test]
fn a_shadow_is_every_glyph_again_moved_and_drawn_first() {
    crate::test_support::text_shadow::a_shadow_is_every_glyph_again_moved_and_drawn_first();
}

#[test]
fn a_shadow_with_no_colour_uses_currentcolor_and_none_paints_nothing() {
    let quads = painted_glyphs(&shadowed_canvas("Ag", "text-shadow: -1px 1px;"));
    assert_eq!(quads.len(), 4);
    assert!(quads[..2].iter().all(|quad| quad.color == RED));
    assert_cast(&quads[0], &quads[2], (-1.0, 1.0));
    let plain = painted_glyphs(&shadowed_canvas("Ag", "text-shadow: none;"));
    assert_eq!(plain.len(), 2, "no shadow, one quad per glyph: {plain:?}");
}

#[test]
fn a_box_shadow_with_no_colour_uses_currentcolor() {
    let html = concat!(
        "<style>",
        "html, body { margin: 0; padding: 0; width: 100%; height: 100%; }",
        "#b { width: 40px; height: 20px; color: #00ff00; box-shadow: 2px 3px 4px; }",
        "</style>",
        "<div id=\"b\"></div>"
    );
    let (mut world, _) = input_canvas(html, 200, 200);
    ui_paint_system(&mut world);
    let shadows = &world.resource::<UiDrawList>().shadow_instances;
    assert_eq!(shadows.len(), 1, "one shadow expected: {shadows:?}");
    assert_eq!(shadows[0].color, GREEN);
}

/// A stroked glyph casts the shadow of its whole ink, stroke and all.
#[test]
fn a_stroked_glyph_casts_its_stroke_too() {
    let quads = painted_glyphs(&shadowed_canvas(
        "Ag",
        "text-shadow: 2px 3px #00ff00; -webkit-text-stroke: 4px #0000ff;",
    ));
    assert_eq!(quads.len(), 8, "shadow fills and strokes, then the text's: {quads:?}");
    assert!(quads[..4].iter().all(|quad| quad.color == GREEN));
    assert!(quads[4..6].iter().all(|quad| quad.color == RED));
    assert!(quads[6..].iter().all(|quad| quad.color == BLUE));
    for (shadow, cast) in quads[..4].iter().zip(&quads[4..]) {
        assert_cast(shadow, cast, (2.0, 3.0));
    }
}

/// A shadow cast down onto the next line stays behind that line's text: every
/// line's shadow is drawn before any line's glyphs.
#[test]
fn every_line_is_shadowed_before_any_line_is_drawn() {
    let quads = painted_glyphs(&shadowed_canvas("A g", "width: 30px; text-shadow: 0px 30px #00ff00;"));
    assert_eq!(quads.len(), 4, "two lines of one glyph each: {quads:?}");
    let (shadows, fills) = quads.split_at(2);
    assert!(shadows.iter().all(|quad| quad.color == GREEN));
    assert!(fills.iter().all(|quad| quad.color == RED));
    assert!(
        fills[1].position[1] > fills[0].position[1] + 20.0,
        "the text wraps onto a second line: {fills:?}"
    );
    for (shadow, fill) in shadows.iter().zip(fills) {
        assert_cast(shadow, fill, (0.0, 30.0));
    }
}

/// A blurred shadow is what `drop-shadow()` draws beneath the glyphs: they go
/// in a layer of their own composited through that effect, and are drawn once.
#[test]
pub(crate) fn a_blurred_shadow_is_the_drop_shadow_of_a_layer_holding_the_glyphs() {
    crate::test_support::text_shadow::a_blurred_shadow_is_the_drop_shadow_of_a_layer_holding_the_glyphs();
}

/// A zero blur is a hard shadow, drawn as the glyphs again with no layer.
#[test]
fn a_zero_blur_is_a_hard_shadow_with_no_layer() {
    let world = shadowed_canvas("Ag", "text-shadow: 2px 3px 0px #00ff00;");
    let draw_list = world.resource::<UiDrawList>();
    assert!(draw_list.layers.is_empty(), "a hard shadow pays for no surface");
    let quads = &draw_list.text_instances;
    assert_eq!(quads.len(), 4, "a shadow and a fill per glyph: {quads:?}");
    assert_cast(&quads[0], &quads[2], (2.0, 3.0));
}

#[test]
fn a_transparent_blurred_shadow_casts_through_a_shadow_only_layer() {
    crate::test_support::text_shadow::a_transparent_blurred_shadow_casts_through_a_shadow_only_layer();
}

/// A hard shadow's glyphs stand on their text's baseline moved by the
/// shadow's offset, so whatever aligns glyphs by their baseline keeps the
/// shadow under the text that cast it.
#[test]
fn a_hard_shadow_stands_on_its_text_s_baseline_moved_by_the_offset() {
    let world = shadowed_canvas("Ag", "margin-top: 10px; text-shadow: 2px 3px #00ff00;");
    let draw_list = world.resource::<UiDrawList>();
    assert_eq!(draw_list.text_instances.len(), 4, "a shadow and a fill per glyph");
    let baseline = |index: usize| {
        draw_list
            .text_baselines
            .get(&index)
            .copied()
            .expect("every glyph states its baseline")
    };
    for glyph in 0..2 {
        let (shadow, fill) = (baseline(glyph), baseline(glyph + 2));
        assert!(
            (shadow - (fill + 3.0)).abs() < 1e-3,
            "the shadow's baseline {shadow} is 3px below the text's {fill}"
        );
    }
    assert!(baseline(2) > 10.0, "the text stands below its box's top edge");
}
