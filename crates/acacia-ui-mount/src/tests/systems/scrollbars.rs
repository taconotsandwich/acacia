//! The bars a box that scrolls derives from standard CSS scrollbar properties.

use super::*;
use crate::systems::scroll::bar::{self, BarPaint};
use crate::test_support::systems::scroll_rest::TALL;

/// The 100x50 viewport of `scroll_canvas` over content as wide as it and 1000
/// pixels tall, its bars styled by `css`. Answers the viewport.
fn tall_box(css: &str) -> (World, Entity, Entity) {
    let (world, entity) = scroll_canvas(css, TALL);
    let viewport = node_index(&world, entity, "#viewport");
    (world, entity, viewport)
}

#[test]
fn an_auto_bar_shows_only_along_the_axis_with_somewhere_to_go() {
    let (world, entity, viewport) = tall_box("overflow: auto;");
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let side = bar::hit(state.scroll_view(&views), state.root(), [98.0, 25.0])
        .expect("the box scrolls down, so a bar runs down its side");
    assert_eq!((side.node, side.axis), (viewport, 1));
    assert_eq!(
        bar::hit(state.scroll_view(&views), state.root(), [50.0, 49.0]),
        None,
        "the box has nothing to scroll across, so no bar runs along its bottom"
    );
}

#[test]
fn scrollbar_width_none_hides_and_scrollbar_color_paints_track_and_thumb() {
    let hidden = tall_box("scrollbar-width: none;");
    let state = canvas(&hidden.0, hidden.1);
    let views = UIWorldViews::new(&hidden.0);
    assert_eq!(bar::hit(state.scroll_view(&views), state.root(), [98.0, 25.0]), None);
    let mut rects = Vec::new();
    bar::paint(state.scroll_view(&views), hidden.2, [0.0, 0.0, 100.0, 50.0], |part| {
        let BarPaint::Rect(r) = part;
        rects.push(r);
    });
    assert!(rects.is_empty());

    let (world, entity, viewport) = tall_box("scrollbar-width: thin; scrollbar-color: #ff0000 #00ff00;");
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let mut rects = Vec::new();
    bar::paint(state.scroll_view(&views), viewport, [0.0, 0.0, 100.0, 50.0], |part| {
        let BarPaint::Rect(r) = part;
        rects.push((r.position, r.size, r.color));
    });
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0], ([94.0, 0.0], [6.0, 50.0], [0.0, 1.0, 0.0, 1.0]));
    assert_eq!(rects[1], ([94.0, 0.0], [6.0, 24.0], [1.0, 0.0, 0.0, 1.0]));
}
