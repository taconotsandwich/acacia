//! The bars a box that scrolls derives and how its pseudo-element parts style them.

use super::*;
use crate::systems::scroll::bar::{self, BarHover, BarPaint, Part};
use crate::test_support::systems::scroll_rest::TALL;
use acacia_ui_style::{PseudoElement, PseudoState};

const BUTTONED: &str = "
#viewport::-acacia-scrollbar { width: 14px; }
#viewport::-acacia-scrollbar-button {
    width: 8px; height: 6px; margin: 4px; border-radius: 1px;
    -acacia-scrollbar-glyph-radius: 1.5px; color: #0000ff; opacity: 0;
}
#viewport:hover::-acacia-scrollbar-button,
#viewport::-acacia-scrollbar-button:hover { opacity: 1; }
";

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
    let (world, entity, viewport) = tall_box("overflow: auto;");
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
fn a_hovered_bar_draws_a_button_at_each_end_and_tracks_part_states() {
    let (mut world, entity, viewport) = tall_box(BUTTONED);
    assert!(
        button_vertices(&world, entity, viewport).is_empty(),
        "a bar no pointer is on draws no buttons when opacity is 0"
    );

    {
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
                    part: Part::Button(1),
                    pressed: None,
                },
            )),
        );
        assert_eq!(
            state.parts.state(viewport, PseudoElement::Scrollbar),
            PseudoState::HOVER
        );
        assert_eq!(
            state.parts.state(viewport, PseudoElement::ScrollbarTrack),
            PseudoState::empty()
        );
        assert_eq!(
            state.parts.state(viewport, PseudoElement::ScrollbarThumb),
            PseudoState::empty()
        );
        assert_eq!(
            state.parts.state(viewport, PseudoElement::ScrollbarButton),
            PseudoState::HOVER
        );

        bar::hover(
            state,
            Some((
                viewport,
                BarHover {
                    axis: 1,
                    part: Part::Thumb,
                    pressed: Some(Part::Thumb),
                },
            )),
        );
        assert_eq!(
            state.parts.state(viewport, PseudoElement::Scrollbar),
            PseudoState::HOVER | PseudoState::ACTIVE
        );
        assert_eq!(
            state.parts.state(viewport, PseudoElement::ScrollbarThumb),
            PseudoState::HOVER | PseudoState::ACTIVE
        );
        assert_eq!(
            state.parts.state(viewport, PseudoElement::ScrollbarTrack),
            PseudoState::empty()
        );
        assert_eq!(
            state.parts.state(viewport, PseudoElement::ScrollbarButton),
            PseudoState::empty()
        );

        bar::hover(
            state,
            Some((
                viewport,
                BarHover {
                    axis: 1,
                    part: Part::Track,
                    pressed: None,
                },
            )),
        );
        assert_eq!(
            state.parts.state(viewport, PseudoElement::ScrollbarTrack),
            PseudoState::HOVER
        );
        assert_eq!(
            state.parts.state(viewport, PseudoElement::ScrollbarThumb),
            PseudoState::empty()
        );
        // Simulate owner hover + restyle for button visibility.
        let mut node = state.live_node_mut(viewport).unwrap();
        let next = node.state().pseudo_state | PseudoState::HOVER;
        node.set_pseudo_state(next);
        node.mark_dirty(DirtyFlags::STYLE_DIRTY);
    }
    ui_style_resolution_system(&mut world);

    let vertices = button_vertices(&world, entity, viewport);
    assert!(!vertices.is_empty(), "a hovered box draws its styled buttons");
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

#[test]
fn scrollbar_display_none_hides_and_corner_paints_between_axes() {
    let hidden = tall_box("#viewport::-acacia-scrollbar { display: none; }");
    let state = canvas(&hidden.0, hidden.1);
    assert_eq!(bar::hit(state.scroll_view(), state.root(), [98.0, 25.0]), None);
    let mut rects = Vec::new();
    bar::paint(state.scroll_view(), hidden.2, [0.0, 0.0, 100.0, 50.0], |part| {
        if let BarPaint::Rect(r) = part {
            rects.push(r);
        }
    });
    assert!(rects.is_empty());

    let (world, entity) = scroll_canvas(
        "#viewport::-acacia-scrollbar { width: 10px; height: 10px; }
         #viewport::-acacia-scrollbar-corner { background-color: #123456; }",
        "<div style='width: 400px; height: 400px;'></div>",
    );
    let viewport = node_index(&world, entity, "#viewport");
    let state = canvas(&world, entity);
    let mut corner_rects = Vec::new();
    bar::paint(state.scroll_view(), viewport, [0.0, 0.0, 100.0, 50.0], |part| {
        if let BarPaint::Rect(r) = part
            && r.position == [90.0, 40.0]
        {
            corner_rects.push((r.position, r.size));
        }
    });
    assert_eq!(corner_rects, vec![([90.0, 40.0], [10.0, 10.0])]);
}
