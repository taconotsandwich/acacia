//! What `text-shadow` paints: a hard shadow is every bitmap the text draws
//! again, moved by the offset and drawn in the shadow's colour before any of
//! the text's own; a blurred one is the drop shadow of a layer holding them.

use super::*;

/// Paint one canvas holding a single red 32px `div` reading `text` under `css`.
fn shadowed_canvas(text: &str, css: &str) -> World {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ margin: 0; }}",
            "div {{ color: #ff0000; font-size: 32px; line-height: 40px; {} }}",
            "</style>",
            "<div>{}</div>"
        ),
        css, text
    );
    let (mut world, _) = input_canvas(&html, 320, 160);
    ui_paint_system(&mut world);
    world
}

fn painted_glyphs(world: &World) -> Vec<acacia_ui_paint::UiTextInstance> {
    world.resource::<UiDrawList>().text_instances.clone()
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// `shadow` is `cast` moved by (`dx`, `dy`): the same bitmap, the same size.
fn assert_cast(
    shadow: &acacia_ui_paint::UiTextInstance,
    cast: &acacia_ui_paint::UiTextInstance,
    (dx, dy): (f32, f32),
) {
    let moved = [
        shadow.position[0] - cast.position[0],
        shadow.position[1] - cast.position[1],
    ];
    assert!(
        (moved[0] - dx).abs() < 1e-3 && (moved[1] - dy).abs() < 1e-3,
        "the shadow sits ({dx}, {dy}) from what casts it: {shadow:?} from {cast:?}"
    );
    assert_eq!(shadow.size, cast.size);
    assert_eq!(shadow.uv_min, cast.uv_min, "the shadow reuses the bitmap");
    assert_eq!(shadow.uv_max, cast.uv_max);
}

#[test]
fn a_shadow_is_every_glyph_again_moved_and_drawn_first() {
    let quads = painted_glyphs(&shadowed_canvas("Ag", "text-shadow: 2px 3px #00ff00;"));
    assert_eq!(quads.len(), 4, "a shadow and a fill per glyph: {quads:?}");
    let (shadows, fills) = quads.split_at(2);
    assert!(
        shadows.iter().all(|quad| quad.color == GREEN),
        "{shadows:?}"
    );
    assert!(fills.iter().all(|quad| quad.color == RED), "{fills:?}");
    for (shadow, fill) in shadows.iter().zip(fills) {
        assert_cast(shadow, fill, (2.0, 3.0));
    }
}

#[test]
fn a_shadow_with_no_colour_is_black_and_none_paints_nothing() {
    let quads = painted_glyphs(&shadowed_canvas("Ag", "text-shadow: -1px 1px;"));
    assert_eq!(quads.len(), 4);
    assert!(
        quads[..2]
            .iter()
            .all(|quad| quad.color == [0.0, 0.0, 0.0, 1.0])
    );
    assert_cast(&quads[0], &quads[2], (-1.0, 1.0));
    let plain = painted_glyphs(&shadowed_canvas("Ag", "text-shadow: none;"));
    assert_eq!(plain.len(), 2, "no shadow, one quad per glyph: {plain:?}");
}

/// A stroked glyph casts the shadow of its whole ink, stroke and all.
#[test]
fn a_stroked_glyph_casts_its_stroke_too() {
    let quads = painted_glyphs(&shadowed_canvas(
        "Ag",
        "text-shadow: 2px 3px #00ff00; text-stroke: 4px #0000ff;",
    ));
    assert_eq!(
        quads.len(),
        8,
        "shadow fills and strokes, then the text's: {quads:?}"
    );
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
    let quads = painted_glyphs(&shadowed_canvas(
        "A g",
        "width: 30px; text-shadow: 0px 30px #00ff00;",
    ));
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
pub(in crate::systems) fn a_blurred_shadow_is_the_drop_shadow_of_a_layer_holding_the_glyphs() {
    let world = shadowed_canvas("Ag", "text-shadow: 2px 3px 8px #00ff00;");
    let draw_list = world.resource::<UiDrawList>();
    assert_eq!(
        only_chain(&draw_list),
        vec![UiEffect::DropShadow {
            offset: [2.0, 3.0],
            deviation: 4.0,
            color: GREEN,
        }],
        "an 8px radius blurs by a 4px deviation, as drop-shadow() does"
    );
    let quads = &draw_list.text_instances;
    assert_eq!(
        quads.len(),
        2,
        "no hard copy, one quad per glyph: {quads:?}"
    );
    assert!(quads.iter().all(|quad| quad.color == RED), "{quads:?}");

    let layer = draw_list
        .layers
        .resolve_order()
        .next()
        .expect("one layer resolves");
    assert_eq!(
        draw_list.layers.reach(layer),
        15.0,
        "three pixels to where the shadow lands, three deviations beyond"
    );
    let held = &draw_list.batches[draw_list.layers.batches(layer)];
    assert!(
        !held.is_empty() && held.iter().all(|batch| batch.kind == BatchKind::Text),
        "the layer holds the glyphs alone: {held:?}"
    );
    let [x0, y0, x1, y1] = quads.iter().fold(
        [f32::MAX, f32::MAX, f32::MIN, f32::MIN],
        |[x0, y0, x1, y1], quad| {
            [
                x0.min(quad.position[0]),
                y0.min(quad.position[1]),
                x1.max(quad.position[0] + quad.size[0]),
                y1.max(quad.position[1] + quad.size[1]),
            ]
        },
    );
    assert_layer_rect(draw_list.layers.content(layer), [x0, y0, x1 - x0, y1 - y0]);
}

/// A zero blur is a hard shadow, drawn as the glyphs again with no layer.
#[test]
fn a_zero_blur_is_a_hard_shadow_with_no_layer() {
    let world = shadowed_canvas("Ag", "text-shadow: 2px 3px 0px #00ff00;");
    let draw_list = world.resource::<UiDrawList>();
    assert!(
        draw_list.layers.is_empty(),
        "a hard shadow pays for no surface"
    );
    let quads = &draw_list.text_instances;
    assert_eq!(quads.len(), 4, "a shadow and a fill per glyph: {quads:?}");
    assert_cast(&quads[0], &quads[2], (2.0, 3.0));
}
