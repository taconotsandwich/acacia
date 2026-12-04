//! The bars a box that scrolls derives: shown along an axis with somewhere to
//! go where its style says `auto`, and drawn with a button at each end while
//! a pointer is on them.

use super::*;
use crate::systems::scroll::bar::{self, BarHover, BarPaint};
use crate::test_support::systems::scroll_rest::TALL;

/// Bars 14 pixels deep with blue triangular buttons, 8 across and 6 along,
/// set 4 in from each end of the track.
const BUTTONED: &str = "scrollbar-size: 14px; scrollbar-button-shape: triangle; \
    scrollbar-button-breadth: 8px; scrollbar-button-length: 6px; scrollbar-button-inset: 4px; \
    scrollbar-button-radius: 1px; scrollbar-button-tip-radius: 1.5px; scrollbar-button-color: #0000ff;";

/// The 100x50 viewport of `scroll_canvas` over content as wide as it and 1000
/// pixels tall, its bars styled by `css`. Answers the viewport.
fn tall_box(css: &str) -> (World, acacia_core::Entity, u32) {
    let (world, entity) = scroll_canvas(css, TALL);
    let viewport = node_index(&world, entity, "#viewport");
    (world, entity, viewport)
}

/// Every vertex of a button shape the viewport's bars paint, as its position,
/// the centre of the circle it belongs to, and its colour.
fn button_vertices(world: &World, entity: acacia_core::Entity, viewport: u32) -> Vec<([f32; 2], [f32; 2], [f32; 4])> {
    let state = canvas(world, entity);
    let mut vertices = Vec::new();
    bar::paint(state.scroll_view(), viewport, [0.0, 0.0, 100.0, 50.0], |part| {
        if let BarPaint::Path(vertex) = part {
            vertices.push((vertex.position, vertex.center, vertex.color));
        }
    });
    vertices
}

#[test]
fn an_auto_bar_shows_only_along_the_axis_with_somewhere_to_go() {
    let (world, entity, viewport) = tall_box("scrollbar-visibility: auto;");
    let state = canvas(&world, entity);
    let side = bar::hit(state.scroll_view(), state.root(), [98.0, 25.0])
        .expect("the box scrolls down, so a bar runs down its side");
    assert_eq!((side.node, side.axis), (viewport, 1));
    assert_eq!(
        bar::hit(state.scroll_view(), state.root(), [50.0, 49.0]),
        None,
        "the box has nothing to scroll across, so no bar runs along its bottom"
    );
}

#[test]
fn a_hovered_bar_draws_a_button_at_each_end() {
    let (mut world, entity, viewport) = tall_box(BUTTONED);
    assert!(
        button_vertices(&world, entity, viewport).is_empty(),
        "a bar no pointer is on draws no buttons"
    );

    let state = world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted");
    bar::hover(
        state,
        Some((
            viewport,
            BarHover {
                axis: 1,
                button: None,
                pressed: None,
            },
        )),
    );
    let vertices = button_vertices(&world, entity, viewport);
    assert!(!vertices.is_empty(), "a hovered bar draws its buttons");
    assert!(
        vertices.iter().all(
            |&(position, _, color)| position.iter().all(|value| value.is_finite()) && color == [0.0, 0.0, 1.0, 1.0]
        ),
        "every vertex is a finite point in the button colour: {vertices:?}"
    );
    let centres = vertices.iter().map(|&(_, centre, _)| centre[1]);
    let (top, bottom) = centres.fold((f32::MAX, f32::MIN), |(low, high), y| (low.min(y), high.max(y)));
    assert!(
        (4.0..=10.0).contains(&top) && (40.0..=46.0).contains(&bottom),
        "one button stands at each end of the bar: {top} and {bottom}"
    );
}
