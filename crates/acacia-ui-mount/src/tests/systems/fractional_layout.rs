//! Boxes keep the fractions layout gives them, and a pointer reads the same
//! fractional boxes paint snaps onto device pixels.

use super::*;
use crate::systems::hit_test::hit_test_canvas_from_window;
use crate::test_support::systems::input_canvas_scaled;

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
        for (index, &item) in items.iter().enumerate() {
            let rect = state.layout_rect(item).expect("the item is laid out");
            assert!(
                (rect.x - index as f32 * 100.0 / 3.0).abs() < 1.0e-4 && (rect.width - 100.0 / 3.0).abs() < 1.0e-4,
                "{scale}: item {index} keeps its third: {rect:?}"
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
