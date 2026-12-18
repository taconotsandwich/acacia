//! Boxes keep the fractions layout gives them: text is as wide as its glyphs,
//! a box as wide as its measured lines breaks them where the measure did, and
//! a pointer reads the same fractional boxes paint snaps onto device pixels.

use super::*;
use crate::systems::hit_test::hit_test_canvas_from_window;
use crate::test_support::systems::input_canvas_scaled;

/// One em of the test font's glyphs: every glyph advances 0.6em.
const ADVANCE: f32 = 0.6;

/// How wide `glyphs` glyphs of the test font set `font_size` pixels tall lay
/// out: the shaper adds their advances up one after another.
fn advances(glyphs: usize, font_size: f32) -> f32 {
    (0..glyphs).fold(0.0, |width, _| width + font_size * ADVANCE)
}

/// A shrink-to-fit box is as wide as its text, fractions and all, and holds
/// it on one line.
#[test]
fn shrink_to_fit_text_keeps_its_fractional_width_on_one_line() {
    let html = r#"<style>
        html, body { margin: 0; }
        #fit { display: inline-block; font-size: 12px; line-height: 20px; }
    </style><div id="fit">Projects</div>"#;
    let (world, entity) = input_canvas(html, 400, 200);
    let state = canvas(&world, entity);
    let fit = state
        .layout_rect(node_index(&world, entity, "#fit"))
        .expect("the box is laid out");
    let text_width = advances(8, 12.0);
    assert_eq!(
        fit.width, text_width,
        "the box is as wide as its eight glyphs, not a whole pixel more: {fit:?}"
    );
    assert_eq!(fit.height, 20.0, "one line: {fit:?}");
}

/// A box that shrinks to its text keeps every word on the one line the
/// measure put them on, though the shaper's own sums can come to a hair more
/// than the width it measured; so does a box that may grow no wider than a
/// hair less than the text, inside the sixty-fourth of a pixel the web lays
/// out in. A tenth of a pixel less is narrower than the text, and its last
/// word breaks onto a line of its own.
#[test]
fn a_line_laid_out_a_hair_narrower_than_it_measured_keeps_every_word() {
    let text_width = 11.0 * ADVANCE * 12.3;
    let html = format!(
        r#"<style>
        html, body {{ margin: 0; }}
        span {{ display: inline-block; font-size: 12.3px; line-height: 20px; }}
        #hair {{ max-width: {hair}px; }}
        #tenth {{ max-width: {tenth}px; }}
    </style><div><span id="free">ab cd ef gh</span></div><div><span id="hair">ab cd ef gh</span></div>
    <div><span id="tenth">ab cd ef gh</span></div>"#,
        hair = text_width - 0.01,
        tenth = text_width - 0.1,
    );
    let (world, entity) = input_canvas(&html, 400, 200);
    let state = canvas(&world, entity);
    let rect = |selector: &str| {
        state
            .layout_rect(node_index(&world, entity, selector))
            .expect("the box is laid out")
    };
    let free = rect("#free");
    assert_eq!(free.width, advances(11, 12.3), "the text's eleven glyphs: {free:?}");
    assert_eq!(free.height, 20.0, "{free:?}");
    let hair = rect("#hair");
    assert_eq!(hair.width, text_width - 0.01, "as wide as it may grow: {hair:?}");
    assert_eq!(hair.height, 20.0, "one line, at the measured width: {hair:?}");
    let tenth = rect("#tenth");
    assert_eq!(tenth.height, 40.0, "the last word on a line of its own: {tenth:?}");
}

/// Three flex items share a 100px row as thirds. Paint puts their edges on
/// whole device pixels: at 0, 33, 67 and 100 at one device pixel per layout
/// pixel, and at 0, 33.5, 66.5 and 100 at two. A pointer on the centre of
/// every device pixel along the row hits the item paint shows there.
#[test]
fn a_pointer_hits_the_third_paint_shows_under_it() {
    let html = r#"<style>
        html, body { margin: 0; }
        #row { display: flex; width: 100px; height: 20px; }
        #row div { flex: 1 1 0; }
    </style><div id="row"><div id="a"></div><div id="b"></div><div id="c"></div></div>"#;
    for (scale, painted_edges) in [(1.0f32, [0.0, 33.0, 67.0, 100.0]), (2.0, [0.0, 33.5, 66.5, 100.0])] {
        let (world, entity) = input_canvas_scaled(html, (200.0 * scale) as u32, (100.0 * scale) as u32, scale.into());
        let state = canvas(&world, entity);
        let items = ["#a", "#b", "#c"].map(|selector| node_index(&world, entity, selector));
        // Flex grow hands each item a third of the row, as f32 holds a third,
        // and the items follow one another by f32 sums.
        let third = 100.0 * (1.0_f32 / 3.0);
        for (&item, left) in items.iter().zip([0.0, third, third + third]) {
            let rect = state.layout_rect(item).expect("the item is laid out");
            assert_eq!([rect.x, rect.width], [left, third], "{scale}: the item keeps its third");
        }
        for pixel in 0..(100.0 * scale) as u32 {
            let centre = (pixel as f32 + 0.5) / scale;
            let shown = (0..3)
                .find(|&index| centre >= painted_edges[index] && centre < painted_edges[index + 1])
                .expect("every pixel of the row is one item's");
            assert_eq!(
                hit_test_canvas_from_window(&world, &state, [centre, 10.0]),
                Some(items[shown]),
                "{scale}: the pointer on device pixel {pixel}, at {centre}"
            );
        }
    }
}
