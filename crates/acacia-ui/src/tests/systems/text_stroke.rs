//! What `text-stroke` paints: a second quad for every glyph, in the stroke
//! colour, drawn after every fill of its line and reaching past the fill on
//! each side.

use super::*;

/// Paint one canvas holding a single red 32px `div` reading "Ag" under `css`.
fn stroked_canvas(css: &str) -> (World, acacia_core::Entity) {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ margin: 0; }}",
            "div {{ color: #ff0000; font-size: 32px; line-height: 40px; {} }}",
            "</style>",
            "<div id=\"t\">Ag</div>"
        ),
        css
    );
    let (mut world, entity) = input_canvas(&html, 320, 160);
    ui_paint_system(&mut world);
    (world, entity)
}

fn painted_glyphs(world: &World) -> Vec<acacia_ui_paint::UiTextInstance> {
    world.resource::<UiDrawList>().text_instances.clone()
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// The edges of a painted quad: left, top, right, bottom.
fn edges(quad: &acacia_ui_paint::UiTextInstance) -> [f32; 4] {
    [
        quad.position[0],
        quad.position[1],
        quad.position[0] + quad.size[0],
        quad.position[1] + quad.size[1],
    ]
}

#[test]
fn unstroked_text_paints_one_quad_per_glyph() {
    let (world, _) = stroked_canvas("");
    let quads = painted_glyphs(&world);
    assert_eq!(quads.len(), 2, "two glyphs, no stroke: {quads:?}");
    assert!(quads.iter().all(|quad| quad.color == RED));
}

#[test]
fn a_stroke_paints_over_every_fill_and_reaches_past_it() {
    let (world, _) = stroked_canvas("text-stroke: 4px #00ff00;");
    let quads = painted_glyphs(&world);
    assert_eq!(quads.len(), 4, "a fill and a stroke per glyph: {quads:?}");
    let (fills, strokes) = quads.split_at(2);
    assert!(fills.iter().all(|quad| quad.color == RED), "{fills:?}");
    assert!(
        strokes.iter().all(|quad| quad.color == GREEN),
        "{strokes:?}"
    );
    for (fill, stroke) in fills.iter().zip(strokes) {
        let [fl, ft, fr, fb] = edges(fill);
        let [sl, st, sr, sb] = edges(stroke);
        assert!(
            sl < fl && st < ft && sr > fr && sb > fb,
            "the stroke reaches past the fill on every side: {stroke:?} around {fill:?}"
        );
        assert_ne!(stroke.uv_min, fill.uv_min, "the stroke is its own bitmap");
    }
}

#[test]
fn a_stroke_with_no_colour_of_its_own_takes_the_text_colour() {
    let (world, _) = stroked_canvas("text-stroke-width: 2px;");
    let quads = painted_glyphs(&world);
    assert_eq!(quads.len(), 4);
    assert!(quads.iter().all(|quad| quad.color == RED));
}

/// A stroke costs no layout, so widening it changes nothing the shape holds;
/// the bitmaps are placed again from the shape already there.
#[test]
fn a_new_stroke_width_places_new_stroke_bitmaps_from_the_same_shape() {
    let (mut world, entity) = stroked_canvas("text-stroke: 1px #00ff00;");
    let narrow = painted_glyphs(&world)[2];

    let restroke = |world: &mut World, width: f32| {
        {
            let store = world.resource_mut::<UiDocumentStore>();
            let state = store.get_mut(entity).expect("the canvas is mounted");
            let node = state.find_authored_node("t").expect("the div is authored");
            set_inline_style_property(state, node, "text-stroke-width", &px_value(width));
        }
        ui_style_resolution_system(world);
        ui_layout_system(world);
        ui_text_shaping_system(world);
        ui_paint_system(world);
        painted_glyphs(world)
    };

    let wide = restroke(&mut world, 6.0);
    assert_eq!(wide.len(), 4);
    assert!(
        wide[2].size[0] >= narrow.size[0] + 4.0,
        "a 6px pen reaches further than a 1px one: {:?} against {:?}",
        wide[2],
        narrow
    );
    assert_eq!(
        restroke(&mut world, 0.0).len(),
        2,
        "a zero-width stroke paints no quad"
    );
}
