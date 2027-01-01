//! Boxes keep the fractions layout gives them: text is as wide as its glyphs,
//! a box as wide as its measured lines breaks them where the measure did, and
//! a pointer reads the same fractional boxes paint snaps onto device pixels.
//! Lines are built from font metrics on whole device pixels, so a canvas
//! whose window changes scale is laid out again.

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
        .layout_rect(&world, node_index(&world, entity, "#fit"))
        .expect("the box is laid out");
    let text_width = advances(8, 12.0);
    assert_eq!(
        fit.width(),
        text_width,
        "the box is as wide as its eight glyphs, not a whole pixel more: {fit:?}"
    );
    assert_eq!(fit.height(), 20.0, "one line: {fit:?}");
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
            .layout_rect(&world, node_index(&world, entity, selector))
            .expect("the box is laid out")
    };
    let free = rect("#free");
    assert_eq!(free.width(), advances(11, 12.3), "the text's eleven glyphs: {free:?}");
    assert_eq!(free.height(), 20.0, "{free:?}");
    let hair = rect("#hair");
    assert_eq!(hair.width(), text_width - 0.01, "as wide as it may grow: {hair:?}");
    assert_eq!(hair.height(), 20.0, "one line, at the measured width: {hair:?}");
    let tenth = rect("#tenth");
    assert_eq!(tenth.height(), 40.0, "the last word on a line of its own: {tenth:?}");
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
            let rect = state.layout_rect(&world, item).expect("the item is laid out");
            assert_eq!(
                [rect.x(), rect.width()],
                [left, third],
                "{scale}: the item keeps its third"
            );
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

/// Text sits in its line with its content area on whole device pixels: the
/// baseline is the font's ascent on device pixels below the line's top, past
/// half of what the line height leaves around that content area. JetBrains
/// Mono's 20.4px ascent and 6px descent at 20px make a 26px `normal` line
/// with the baseline 20px down at one device pixel per layout pixel, and a
/// 26.5px one with it 20.5px down at two; a 31px line puts it 22.5px and
/// 22.75px down. A paragraph and a flex item's text place it alike, every
/// glyph sits on it, and the content area stays inside the line.
#[test]
fn text_sits_in_its_line_with_its_content_area_on_device_pixels() {
    let html = r#"<style>
        html, body { margin: 0; }
        div { font-size: 20px; }
        .tall { line-height: 31px; }
        .flex { display: flex; }
    </style><div id="normal">ab</div><div id="tall" class="tall">ab</div>
    <div id="flex" class="flex">ab</div><div id="tall-flex" class="tall flex">ab</div>"#;
    for (scale, content, normal, tall) in [
        (1.0_f32, [20.0, 6.0], [26.0, 20.0], [31.0, 22.5]),
        (2.0, [20.5, 6.0], [26.5, 20.5], [31.0, 22.75]),
    ] {
        let (world, entity) = input_canvas_scaled(html, (200.0 * scale) as u32, (200.0 * scale) as u32, scale.into());
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&state);
        let on_device_pixels = |length: f32| (length * scale).round() / scale;
        for (selector, [line_height, baseline]) in [
            ("#normal", normal),
            ("#tall", tall),
            ("#flex", normal),
            ("#tall-flex", tall),
        ] {
            let text = view
                .direct_text_nodes(node_index(&world, entity, selector))
                .next()
                .expect("the box holds its text");
            let line = &view.shaped_text(text).expect("the text is shaped").lines[0];
            assert_eq!(
                [line.line_height, line.y - line.top],
                [line_height, baseline],
                "{scale}: {selector}"
            );
            for glyph in &line.glyphs {
                assert_eq!(glyph.y, line.y, "{scale}: {selector}: a glyph off the baseline");
            }
            let [above, below] = [line.ascent, line.descent].map(on_device_pixels);
            assert_eq!([above, below], content, "{scale}: {selector}: the content area");
            assert!(
                line.y - above >= line.top && line.y + below <= line.top + line.line_height,
                "{scale}: {selector}: the content area leaves the line: {line:?}"
            );
        }
    }
}

/// A window that moves to a display of another scale lays its canvas out
/// again, though the canvas keeps its size, and its lines are built on the
/// new display's device pixels; a frame that changes nothing lays nothing
/// out.
#[test]
fn a_new_device_ratio_lays_the_canvas_out_again() {
    let html = r#"<style>
        html, body { margin: 0; }
        div { font-size: 20px; }
    </style><div id="normal">ab</div>"#;
    let (mut world, entity) = input_canvas_scaled(html, 200, 200, 1.0);
    let normal = node_index(&world, entity, "#normal");
    let height = |world: &acacia_ecs::World| canvas(world, entity).layout_rect(world, normal).unwrap().height();
    assert_eq!(height(&world), 26.0);
    for (scale, expected) in [(2.0_f32, 26.5), (1.0, 26.0)] {
        {
            let mut window = world.resource_mut::<acacia_window::WindowState>();
            window.width = (200.0 * scale) as u32;
            window.height = (200.0 * scale) as u32;
            window.scale_factor = scale.into();
        }
        crate::test_support::take();
        crate::systems::ui_frame_context_system(&mut world);
        crate::systems::ui_layout_system(&mut world);
        assert!(
            crate::test_support::take().contains(&crate::test_support::Work::Layout(normal)),
            "{scale}: the scale change lays the box out again"
        );
        assert_eq!(height(&world), expected, "{scale}: the line on the new device pixels");

        crate::systems::ui_frame_context_system(&mut world);
        crate::systems::ui_layout_system(&mut world);
        assert!(
            !crate::test_support::take().contains(&crate::test_support::Work::Layout(normal)),
            "{scale}: the same scale again lays nothing out"
        );
    }
}
